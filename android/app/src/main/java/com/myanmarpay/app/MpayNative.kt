package com.myanmarpay.app
object MpayNative {
    init {
        System.loadLibrary("myanmar_pay_ffi")
        System.loadLibrary("mpay_jni")
    }
    external fun nativeNew(nowSec: Long, bootCount: Long): Long
    external fun nativeRestore(snapshot: String): Long
    external fun nativeExportSnapshot(handle: Long): String
    external fun nativeCreateOrder(handle: Long, thread: String, totalMmk: Long, ttlSec: Long, nowSec: Long, bootCount: Long, entropy: Long): String
    external fun nativeIngestNotification(handle: Long, pkg: String, sig: String, slot: String, title: String, body: String, postedTs: Long, nowSec: Long, bootCount: Long): String
    external fun nativeIngestSms(handle: Long, sender: String, slot: String, body: String, recvTs: Long, nowSec: Long, bootCount: Long): String
    external fun nativeCheckSlipOcr(handle: Long, ocrText: String, slipMemo: String?, nowSec: Long, bootCount: Long): String
    external fun nativeVerifyAndApply(handle: Long, ledgerId: Long, scopedOrderId: Long, slipMemo: String?, nowSec: Long, bootCount: Long): String
    external fun nativeFree(handle: Long)
}
