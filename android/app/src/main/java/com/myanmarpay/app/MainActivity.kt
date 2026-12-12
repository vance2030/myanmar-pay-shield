package com.myanmarpay.app
import android.Manifest
import android.app.ActivityManager
import android.content.*
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.text.InputType
import android.widget.*
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.io.File

class MainActivity : AppCompatActivity() {
    private lateinit var statusText: TextView
    private lateinit var logText: TextView
    private var lastMemoReply = ""
    private var engineState = "INIT"

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        installCrashRecorder()
        engineState = EngineCoordinator.init(this)
        ListenerWatchdogWorker.schedule(this)

        val root = ScrollView(this)
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(32, 32, 32, 32) }
        root.addView(col)

        statusText = TextView(this).apply { textSize = 14f }
        col.addView(statusText)

        col.addView(Button(this).apply {
            text = "1. Enable Notification Listener"
            setOnClickListener { startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) }
        })
        col.addView(Button(this).apply {
            text = "2. Grant SMS Fallback Permission"
            setOnClickListener {
                ActivityCompat.requestPermissions(this@MainActivity, arrayOf(Manifest.permission.RECEIVE_SMS, Manifest.permission.READ_SMS), 101)
            }
        })
        col.addView(Button(this).apply {
            text = "3. Whitelist Battery Optimization"
            setOnClickListener {
                startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply { data = Uri.parse("package:$packageName") })
            }
        })
        col.addView(Button(this).apply {
            text = "4. Auto-Scan Installed Wallet Certs (Step 4A)"
            setOnClickListener { showWalletCertsDialog() }
        })
        col.addView(Button(this).apply {
            text = "Show Last Crash / OS Exit Reason"
            setOnClickListener { showCrashInfoDialog() }
        })

        val etBuyer = EditText(this).apply { hint = "Customer Name (e.g. Ma Moe)" }
        val etAmount = EditText(this).apply { hint = "Amount MMK (e.g. 25000)"; inputType = InputType.TYPE_CLASS_NUMBER }
        col.addView(etBuyer); col.addView(etAmount)
        col.addView(Button(this).apply {
            text = "Create #XXXX Express Order"
            setOnClickListener {
                try {
                    val amt = etAmount.text.toString().trim().toLongOrNull() ?: 0L
                    if (amt <= 0L) {
                        Toast.makeText(this@MainActivity, "Enter valid amount", Toast.LENGTH_SHORT).show()
                        return@setOnClickListener
                    }
                    val res = EngineCoordinator.createOrder(this@MainActivity, etBuyer.text.toString().ifBlank { "Customer" }, amt)
                    val obj = JSONObject(res)
                    if (obj.optBoolean("ok", false)) {
                        val code = obj.optString("memo_code")
                        lastMemoReply = "ငွေလွှဲလျှင် မှတ်ချက်တွင် $code ထည့်ပေးပါ ($amt Ks)"
                        Toast.makeText(this@MainActivity, "Order Code: $code", Toast.LENGTH_LONG).show()
                    } else {
                        Toast.makeText(this@MainActivity, "Order Error: $res", Toast.LENGTH_LONG).show()
                    }
                    refreshStatus(engineState)
                } catch (t: Throwable) {
                    EngineCoordinator.appendLog("UI_ERR: ${t.stackTraceToString()}")
                    refreshStatus(engineState)
                }
            }
        })
        col.addView(Button(this).apply {
            text = "Copy Reply Code"
            setOnClickListener {
                if (lastMemoReply.isNotEmpty()) {
                    (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("Memo", lastMemoReply))
                    Toast.makeText(this@MainActivity, "Copied!", Toast.LENGTH_SHORT).show()
                }
            }
        })

        val etLid = EditText(this).apply { hint = "Ledger ID"; inputType = InputType.TYPE_CLASS_NUMBER }
        val etOid = EditText(this).apply { hint = "Order ID (-1 for auto)"; inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_SIGNED }
        val etMemo = EditText(this).apply { hint = "Slip Memo Code (e.g. #7K9M)" }
        col.addView(etLid); col.addView(etOid); col.addView(etMemo)
        col.addView(Button(this).apply {
            text = "Verify / Apply Ledger"
            setOnClickListener {
                val lid = etLid.text.toString().toLongOrNull() ?: return@setOnClickListener
                EngineCoordinator.manualVerify(this@MainActivity, lid, etOid.text.toString().toLongOrNull() ?: -1L, etMemo.text.toString().ifBlank { null })
                refreshStatus(engineState)
            }
        })

        logText = TextView(this).apply { textSize = 12f }
        col.addView(logText)
        setContentView(root)
        EngineCoordinator.setListener { runOnUiThread { refreshStatus(engineState) } }
        refreshStatus(engineState)
    }

    override fun onResume() { super.onResume(); refreshStatus(engineState) }

    private fun installCrashRecorder() {
        val prev = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { t, e ->
            try { File(filesDir, "last_crash.txt").writeText(e.stackTraceToString()) } catch (_: Throwable) {}
            prev?.uncaughtException(t, e)
        }
    }

    private fun showCrashInfoDialog() {
        val sb = StringBuilder()
        val f = File(filesDir, "last_crash.txt")
        if (f.exists()) sb.append("=== Last Java/Kotlin Crash ===\n").append(f.readText().take(1200)).append("\n\n")
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            try {
                val am = getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
                val exits = am.getHistoricalProcessExitReasons(packageName, 0, 3)
                sb.append("=== OS Historical Exit Reasons ===\n")
                for (ex in exits) {
                    sb.append("Reason=${ex.reason} Status=${ex.status} Desc=${ex.description}\n")
                    val trace = ex.traceInputStream?.bufferedReader()?.readText()?.take(1000)
                    if (!trace.isNullOrBlank()) sb.append(trace).append("\n")
                }
            } catch (t: Throwable) { sb.append("ExitInfo Err: ${t.message}\n") }
        }
        val msg = sb.toString().ifBlank { "No crash recorded." }
        AlertDialog.Builder(this)
            .setTitle("Crash & Exit Diagnostics")
            .setMessage(msg)
            .setPositiveButton("Copy") { _, _ ->
                (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("Crash", msg))
            }
            .setNegativeButton("Close", null).show()
    }

    @Suppress("DEPRECATION")
    private fun showWalletCertsDialog() {
        val keywords = listOf("kbz", "kpay", "wave", "cbpay", "cbbank", "aya", "uab", "yoma", "mab", "abank", "mytelpay", "mpitesan")
        val pm = packageManager
        val apps = pm.getInstalledApplications(0)
        val found = apps.mapNotNull { info ->
            val pkg = info.packageName
            val label = pm.getApplicationLabel(info).toString()
            val hay = "${pkg.lowercase()} ${label.lowercase()}"
            if (pkg != packageName && keywords.any { hay.contains(it) }) {
                val sha = CertExtractor.getSigningSha256(this, pkg)
                "$label\nPkg: $pkg\nSHA256: $sha"
            } else null
        }
        val out = if (found.isEmpty()) "No matching Myanmar wallet apps found." else found.joinToString("\n\n")
        AlertDialog.Builder(this)
            .setTitle("Installed Wallet Certs (${found.size})")
            .setMessage(out)
            .setPositiveButton("Copy All") { _, _ ->
                (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("Certs", out))
                Toast.makeText(this, "Copied Certs!", Toast.LENGTH_SHORT).show()
            }
            .setNegativeButton("Close", null).show()
    }

    private fun isNotifEnabled(): Boolean {
        val cn = ComponentName(this, NotificationCaptureService::class.java).flattenToString()
        return (Settings.Secure.getString(contentResolver, "enabled_notification_listeners") ?: "").contains(cn)
    }

    private fun refreshStatus(state: String) {
        val smsOk = ContextCompat.checkSelfPermission(this, Manifest.permission.RECEIVE_SMS) == PackageManager.PERMISSION_GRANTED
        val batOk = (getSystemService(Context.POWER_SERVICE) as PowerManager).isIgnoringBatteryOptimizations(packageName)
        statusText.text = "Engine: $state\nListener: ${if (isNotifEnabled()) "ON" else "OFF"} | SMS: ${if (smsOk) "OK" else "NO"} | Battery: ${if (batOk) "OK" else "NO"}\n$lastMemoReply"
        logText.text = "\n--- Live Log ---\n" + EngineCoordinator.getLogs().joinToString("\n\n")
    }
}
