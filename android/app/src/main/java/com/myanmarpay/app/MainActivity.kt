package com.myanmarpay.app
import android.Manifest
import android.content.*
import android.content.pm.PackageManager
import android.net.Uri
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

class MainActivity : AppCompatActivity() {
    private lateinit var statusText: TextView
    private lateinit var logText: TextView
    private var lastMemoReply = ""

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val initState = EngineCoordinator.init(this)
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
            text = "Android 15/16 Restricted Settings Guide"
            setOnClickListener {
                AlertDialog.Builder(this@MainActivity)
                    .setTitle("Restricted Settings Unlock")
                    .setMessage("1. Open App Info\n2. Tap top-right 3 dots (⋮)\n3. Tap 'Allow restricted settings'\n4. Enable Notification Listener.")
                    .setPositiveButton("Open App Info") { _, _ ->
                        startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply { data = Uri.fromParts("package", packageName, null) })
                    }
                    .setNegativeButton("Close", null).show()
            }
        })

        val etBuyer = EditText(this).apply { hint = "Customer Name (e.g. Ma Moe)" }
        val etAmount = EditText(this).apply { hint = "Amount MMK (e.g. 25000)"; inputType = InputType.TYPE_CLASS_NUMBER }
        col.addView(etBuyer); col.addView(etAmount)
        col.addView(Button(this).apply {
            text = "Create #XXXX Express Order"
            setOnClickListener {
                val amt = etAmount.text.toString().toLongOrNull() ?: 0L
                if (amt <= 0L) return@setOnClickListener
                val res = EngineCoordinator.createOrder(this@MainActivity, etBuyer.text.toString().ifBlank { "Customer" }, amt)
                val obj = JSONObject(res)
                if (obj.optBoolean("ok", false)) {
                    val code = obj.optString("memo_code")
                    lastMemoReply = "ငွေလွှဲလျှင် မှတ်ချက်တွင် $code ထည့်ပေးပါ ($amt Ks)"
                    Toast.makeText(this@MainActivity, "Order Code: $code", Toast.LENGTH_LONG).show()
                }
                refreshStatus(initState)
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
                refreshStatus(initState)
            }
        })

        logText = TextView(this).apply { textSize = 12f }
        col.addView(logText)
        setContentView(root)
        EngineCoordinator.setListener { runOnUiThread { refreshStatus(initState) } }
        refreshStatus(initState)
    }

    override fun onResume() { super.onResume(); refreshStatus("READY") }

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
