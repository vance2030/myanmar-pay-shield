package com.myanmarpay.app
import android.content.Context
import android.provider.Settings
import org.json.JSONObject
import java.security.SecureRandom
import java.util.concurrent.CopyOnWriteArrayList

object EngineCoordinator {
    private val lock = Any()
    private val rng = SecureRandom()
    private var handle: Long = 0L
    private val logs = CopyOnWriteArrayList<String>()
    private var listener: (() -> Unit)? = null

    fun setListener(cb: (() -> Unit)?) { listener = cb }
    fun getLogs(): List<String> = logs.toList()
    private fun nowSec(): Long = System.currentTimeMillis() / 1000L
    private fun bootCount(ctx: Context): Long = try {
        Settings.Global.getInt(ctx.contentResolver, Settings.Global.BOOT_COUNT, 1).toLong()
    } catch (_: Throwable) { 1L }

    private fun ensureInitLocked(ctx: Context) {
        if (handle != 0L) return
        val snap = SnapshotStore.load(ctx)
        if (snap != null) {
            val h = MpayNative.nativeRestore(snap)
            if (h == 0L) throw IllegalStateException("Snapshot integrity check failed")
            handle = h
            appendLog("Restored encrypted ledger")
        } else {
            handle = MpayNative.nativeNew(nowSec(), bootCount(ctx))
            saveLocked(ctx)
            appendLog("Initialized fresh ledger")
        }
    }

    private fun saveLocked(ctx: Context) {
        val snap = MpayNative.nativeExportSnapshot(handle)
        if (snap.startsWith("MYPAY1|")) SnapshotStore.saveAtomic(ctx, snap)
    }

    fun appendLog(msg: String) {
        logs.add(0, msg)
        if (logs.size > 40) logs.removeAt(logs.lastIndex)
        listener?.invoke()
    }

    fun init(ctx: Context): String = synchronized(lock) {
        try { ensureInitLocked(ctx.applicationContext); "READY" }
        catch (t: Throwable) { appendLog("INIT_ERR: ${t.stackTraceToString()}"); "ERROR: ${t.message}" }
    }

    fun createOrder(ctx: Context, thread: String, totalMmk: Long): String = synchronized(lock) {
        try {
            val app = ctx.applicationContext
            ensureInitLocked(app)
            val res = MpayNative.nativeCreateOrder(handle, thread, totalMmk, 1800L, nowSec(), bootCount(app), rng.nextLong() and 0x7fffffffffffffffL)
            saveLocked(app); appendLog("ORDER: $res"); res
        } catch (t: Throwable) {
            appendLog("ORDER_ERR: ${t.stackTraceToString()}")
            "{\"ok\":false,\"error\":\"KOTLIN_ERR\",\"detail\":\"${t.message}\"}"
        }
    }

    fun onNotification(ctx: Context, pkg: String, slot: String, title: String, body: String, postedTs: Long): String = synchronized(lock) {
        try {
            val app = ctx.applicationContext
            ensureInitLocked(app)
            val sig = CertExtractor.getSigningSha256(app, pkg)
            val res = MpayNative.nativeIngestNotification(handle, pkg, sig, slot, title, body, postedTs, nowSec(), bootCount(app))
            val obj = JSONObject(res)
            if (obj.optBoolean("ok", false)) {
                saveLocked(app)
                val st = obj.optString("status")
                if (st == "CREATED" || st == "MERGED_DUPLICATE") {
                    val v = MpayNative.nativeVerifyAndApply(handle, obj.optLong("ledger_id"), -1L, null, nowSec(), bootCount(app))
                    saveLocked(app); appendLog("NOTIF[$pkg]: $res -> $v"); return v
                }
                appendLog("NOTIF[$pkg]: $res")
            } else if (obj.optString("detail") != "UntrustedPackage") {
                appendLog("NOTIF[$pkg]: $res | title=$title | body=$body")
            }
            res
        } catch (t: Throwable) {
            appendLog("NOTIF_ERR[$pkg]: ${t.message}")
            "{\"ok\":false,\"error\":\"NOTIF_ERR\"}"
        }
    }

    fun onSms(ctx: Context, sender: String, body: String, recvTs: Long): String = synchronized(lock) {
        try {
            val app = ctx.applicationContext
            ensureInitLocked(app)
            val res = MpayNative.nativeIngestSms(handle, sender, "sms_default", body, recvTs, nowSec(), bootCount(app))
            val obj = JSONObject(res)
            if (obj.optBoolean("ok", false)) {
                saveLocked(app)
                val st = obj.optString("status")
                if (st == "CREATED" || st == "MERGED_DUPLICATE") {
                    val v = MpayNative.nativeVerifyAndApply(handle, obj.optLong("ledger_id"), -1L, null, nowSec(), bootCount(app))
                    saveLocked(app); appendLog("SMS[$sender]: $res -> $v"); return v
                }
            }
            appendLog("SMS[$sender]: $res"); res
        } catch (t: Throwable) {
            appendLog("SMS_ERR[$sender]: ${t.message}")
            "{\"ok\":false,\"error\":\"SMS_ERR\"}"
        }
    }

    fun checkSlipOcr(ctx: Context, ocrText: String, slipMemo: String?): String = synchronized(lock) {
        try {
            val app = ctx.applicationContext
            ensureInitLocked(app)
            val res = MpayNative.nativeCheckSlipOcr(handle, ocrText, slipMemo, nowSec(), bootCount(app))
            saveLocked(app); appendLog("SLIP_OCR: $res"); res
        } catch (t: Throwable) {
            appendLog("SLIP_ERR: ${t.message}")
            "{\"ok\":false,\"error\":\"SLIP_ERR\"}"
        }
    }

    fun manualVerify(ctx: Context, lid: Long, oid: Long, memo: String?): String = synchronized(lock) {
        try {
            val app = ctx.applicationContext
            ensureInitLocked(app)
            val res = MpayNative.nativeVerifyAndApply(handle, lid, oid, memo, nowSec(), bootCount(app))
            saveLocked(app); appendLog("VERIFY[L=$lid]: $res"); res
        } catch (t: Throwable) {
            appendLog("VERIFY_ERR: ${t.message}")
            "{\"ok\":false,\"error\":\"VERIFY_ERR\"}"
        }
    }
}
