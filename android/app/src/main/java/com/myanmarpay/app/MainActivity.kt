package com.myanmarpay.app
import android.Manifest
import android.content.*
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.text.InputType
import android.widget.*
import androidx.activity.result.contract.ActivityResultContracts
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

    private val pickSlipLauncher = registerForActivityResult(ActivityResultContracts.GetContent()) { uri: Uri? ->
        if (uri != null) analyzeSlipUri(uri)
    }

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
            text = "2. Grant SMS + Battery Whitelist"
            setOnClickListener {
                ActivityCompat.requestPermissions(this@MainActivity, arrayOf(Manifest.permission.RECEIVE_SMS, Manifest.permission.READ_SMS), 101)
                startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply { data = Uri.parse("package:$packageName") })
            }
        })
        col.addView(Button(this).apply {
            text = "3. China ROM Push Fix (Google Play Services)"
            setOnClickListener { showChinaRomPushDialog() }
        })
        col.addView(Button(this).apply {
            text = "4. Scan Slip Image (Offline ML Kit OCR)"
            setOnClickListener { pickSlipLauncher.launch("image/*") }
        })
        col.addView(Button(this).apply {
            text = "5. Auto-Scan Installed Wallet Certs"
            setOnClickListener { showWalletCertsDialog() }
        })

        val etBuyer = EditText(this).apply { hint = "Customer Name (e.g. Ma Hla)" }
        val etAmount = EditText(this).apply { hint = "Amount MMK (e.g. 1000)"; inputType = InputType.TYPE_CLASS_NUMBER }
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
        handleIncomingShare(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIncomingShare(intent)
    }

    @Suppress("DEPRECATION")
    private fun handleIncomingShare(i: Intent?) {
        if (i?.action == Intent.ACTION_SEND && i.type?.startsWith("image/") == true) {
            val uri: Uri? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                i.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                i.getParcelableExtra(Intent.EXTRA_STREAM)
            }
            if (uri != null) analyzeSlipUri(uri)
        }
    }

    private fun analyzeSlipUri(uri: Uri) {
        Toast.makeText(this, "Scanning Slip Offline...", Toast.LENGTH_SHORT).show()
        SlipAnalyzer.analyzeUri(this, uri) { summary ->
            runOnUiThread {
                AlertDialog.Builder(this)
                    .setTitle("Offline Slip Scan Result")
                    .setMessage(summary)
                    .setPositiveButton("OK", null)
                    .show()
                refreshStatus(engineState)
            }
        }
    }

    private fun showChinaRomPushDialog() {
        AlertDialog.Builder(this)
            .setTitle("China ROM Push Notification Fix (${Build.MANUFACTURER})")
            .setMessage(
                "For KBZPay FCM push notifications to arrive on Xiaomi/China ROM:\n" +
                    "1. Open Google Play Services info -> Enable Notifications, Autostart & Battery 'No restrictions'\n" +
                    "2. Do the same for KBZPay\n" +
                    "3. Reboot phone once."
            )
            .setPositiveButton("Open Google Play Services") { _, _ ->
                try {
                    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                        data = Uri.fromParts("package", "com.google.android.gms", null)
                    })
                } catch (_: Throwable) {
                    Toast.makeText(this, "Google Play Services not found", Toast.LENGTH_SHORT).show()
                }
            }
            .setNeutralButton("Xiaomi Autostart") { _, _ ->
                try {
                    startActivity(Intent().setComponent(ComponentName(
                        "com.miui.securitycenter",
                        "com.miui.permcenter.autostart.AutoStartManagementActivity"
                    )))
                } catch (_: Throwable) {
                    Toast.makeText(this, "Open Security -> Permissions -> Autostart manually", Toast.LENGTH_LONG).show()
                }
            }
            .setNegativeButton("Close", null)
            .show()
    }

    override fun onResume() { super.onResume(); refreshStatus(engineState) }

    private fun installCrashRecorder() {
        val prev = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { t, e ->
            try { File(filesDir, "last_crash.txt").writeText(e.stackTraceToString()) } catch (_: Throwable) {}
            prev?.uncaughtException(t, e)
        }
    }

    @Suppress("DEPRECATION")
    private fun showWalletCertsDialog() {
        val keywords = listOf("kbz", "kpay", "wave", "cbpay", "cbbank", "aya", "uab", "yoma", "mab", "abank", "mytelpay", "mpitesan")
        val pm = packageManager
        val found = pm.getInstalledApplications(0).mapNotNull { info ->
            val pkg = info.packageName
            val label = pm.getApplicationLabel(info).toString()
            val hay = "${pkg.lowercase()} ${label.lowercase()}"
            if (pkg != packageName && keywords.any { hay.contains(it) }) {
                "$label\nPkg: $pkg\nSHA256: ${CertExtractor.getSigningSha256(this, pkg)}"
            } else null
        }
        val out = if (found.isEmpty()) "No matching Myanmar wallet apps found." else found.joinToString("\n\n")
        AlertDialog.Builder(this)
            .setTitle("Installed Wallet Certs (${found.size})")
            .setMessage(out)
            .setPositiveButton("Copy All") { _, _ ->
                (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("Certs", out))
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
