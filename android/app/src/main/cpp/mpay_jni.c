#include <jni.h>
#include <stdint.h>
#include <stdlib.h>

extern void* mpay_engine_new(uint64_t now_sec, uint64_t boot_count);
extern void* mpay_engine_restore(const char* snapshot_cstr, char** out_err);
extern char* mpay_engine_export_snapshot(const void* handle);
extern char* mpay_create_order(void* handle, const char* thread, uint64_t total_mmk,
                               uint64_t ttl_sec, uint64_t now_sec, uint64_t boot_count, uint64_t entropy);
extern char* mpay_ingest_notification(void* handle, const char* pkg, const char* sig,
                                      const char* slot, const char* title, const char* body,
                                      uint64_t posted_ts, uint64_t now_sec, uint64_t boot_count);
extern char* mpay_ingest_sms(void* handle, const char* sender, const char* slot, const char* body,
                             uint64_t recv_ts, uint64_t now_sec, uint64_t boot_count);
extern char* mpay_check_slip_ocr(void* handle, const char* ocr_text, const char* slip_memo,
                                 uint64_t now_sec, uint64_t boot_count);
extern char* mpay_verify_and_apply(void* handle, uint64_t ledger_id, int64_t scoped_order_id,
                                   const char* slip_memo, uint64_t now_sec, uint64_t boot_count);
extern void mpay_free_string(char* ptr);
extern void mpay_engine_free(void* handle);

static jstring consume_rust_str(JNIEnv* env, char* ptr) {
    if (!ptr) return (*env)->NewStringUTF(env, "{\"ok\":false,\"error\":\"JNI_NULL\"}");
    jstring out = (*env)->NewStringUTF(env, ptr);
    mpay_free_string(ptr);
    return out;
}

JNIEXPORT jlong JNICALL Java_com_myanmarpay_app_MpayNative_nativeNew(JNIEnv* env, jclass cls, jlong nowSec, jlong bootCount) {
    (void)env; (void)cls;
    return (jlong)(intptr_t)mpay_engine_new((uint64_t)nowSec, (uint64_t)bootCount);
}

JNIEXPORT jlong JNICALL Java_com_myanmarpay_app_MpayNative_nativeRestore(JNIEnv* env, jclass cls, jstring snapshot) {
    (void)cls;
    if (!snapshot) return 0;
    const char* snap = (*env)->GetStringUTFChars(env, snapshot, NULL);
    if (!snap) return 0;
    char* err = NULL;
    void* h = mpay_engine_restore(snap, &err);
    (*env)->ReleaseStringUTFChars(env, snapshot, snap);
    if (err) mpay_free_string(err);
    return (jlong)(intptr_t)h;
}

JNIEXPORT jstring JNICALL Java_com_myanmarpay_app_MpayNative_nativeExportSnapshot(JNIEnv* env, jclass cls, jlong handle) {
    (void)cls;
    return consume_rust_str(env, mpay_engine_export_snapshot((void*)(intptr_t)handle));
}

JNIEXPORT jstring JNICALL Java_com_myanmarpay_app_MpayNative_nativeCreateOrder(
    JNIEnv* env, jclass cls, jlong handle, jstring thread, jlong totalMmk,
    jlong ttlSec, jlong nowSec, jlong bootCount, jlong entropy) {
    (void)cls;
    const char* t = thread ? (*env)->GetStringUTFChars(env, thread, NULL) : "";
    char* res = mpay_create_order((void*)(intptr_t)handle, t, (uint64_t)totalMmk, (uint64_t)ttlSec,
                                  (uint64_t)nowSec, (uint64_t)bootCount, (uint64_t)entropy);
    if (thread && t) (*env)->ReleaseStringUTFChars(env, thread, t);
    return consume_rust_str(env, res);
}

JNIEXPORT jstring JNICALL Java_com_myanmarpay_app_MpayNative_nativeIngestNotification(
    JNIEnv* env, jclass cls, jlong handle, jstring pkg, jstring sig, jstring slot,
    jstring title, jstring body, jlong postedTs, jlong nowSec, jlong bootCount) {
    (void)cls;
    const char* p = pkg ? (*env)->GetStringUTFChars(env, pkg, NULL) : "";
    const char* s = sig ? (*env)->GetStringUTFChars(env, sig, NULL) : "";
    const char* sl = slot ? (*env)->GetStringUTFChars(env, slot, NULL) : "";
    const char* ti = title ? (*env)->GetStringUTFChars(env, title, NULL) : "";
    const char* bo = body ? (*env)->GetStringUTFChars(env, body, NULL) : "";
    char* res = mpay_ingest_notification((void*)(intptr_t)handle, p, s, sl, ti, bo,
                                         (uint64_t)postedTs, (uint64_t)nowSec, (uint64_t)bootCount);
    if (pkg && p) (*env)->ReleaseStringUTFChars(env, pkg, p);
    if (sig && s) (*env)->ReleaseStringUTFChars(env, sig, s);
    if (slot && sl) (*env)->ReleaseStringUTFChars(env, slot, sl);
    if (title && ti) (*env)->ReleaseStringUTFChars(env, title, ti);
    if (body && bo) (*env)->ReleaseStringUTFChars(env, body, bo);
    return consume_rust_str(env, res);
}

JNIEXPORT jstring JNICALL Java_com_myanmarpay_app_MpayNative_nativeIngestSms(
    JNIEnv* env, jclass cls, jlong handle, jstring sender, jstring slot, jstring body,
    jlong recvTs, jlong nowSec, jlong bootCount) {
    (void)cls;
    const char* se = sender ? (*env)->GetStringUTFChars(env, sender, NULL) : "";
    const char* sl = slot ? (*env)->GetStringUTFChars(env, slot, NULL) : "";
    const char* bo = body ? (*env)->GetStringUTFChars(env, body, NULL) : "";
    char* res = mpay_ingest_sms((void*)(intptr_t)handle, se, sl, bo, (uint64_t)recvTs, (uint64_t)nowSec, (uint64_t)bootCount);
    if (sender && se) (*env)->ReleaseStringUTFChars(env, sender, se);
    if (slot && sl) (*env)->ReleaseStringUTFChars(env, slot, sl);
    if (body && bo) (*env)->ReleaseStringUTFChars(env, body, bo);
    return consume_rust_str(env, res);
}

JNIEXPORT jstring JNICALL Java_com_myanmarpay_app_MpayNative_nativeCheckSlipOcr(
    JNIEnv* env, jclass cls, jlong handle, jstring ocrText, jstring slipMemo,
    jlong nowSec, jlong bootCount) {
    (void)cls;
    const char* ot = ocrText ? (*env)->GetStringUTFChars(env, ocrText, NULL) : "";
    const char* mo = slipMemo ? (*env)->GetStringUTFChars(env, slipMemo, NULL) : NULL;
    char* res = mpay_check_slip_ocr((void*)(intptr_t)handle, ot, mo, (uint64_t)nowSec, (uint64_t)bootCount);
    if (ocrText && ot) (*env)->ReleaseStringUTFChars(env, ocrText, ot);
    if (slipMemo && mo) (*env)->ReleaseStringUTFChars(env, slipMemo, mo);
    return consume_rust_str(env, res);
}

JNIEXPORT jstring JNICALL Java_com_myanmarpay_app_MpayNative_nativeVerifyAndApply(
    JNIEnv* env, jclass cls, jlong handle, jlong ledgerId, jlong scopedOrderId,
    jstring slipMemo, jlong nowSec, jlong bootCount) {
    (void)cls;
    const char* memo = slipMemo ? (*env)->GetStringUTFChars(env, slipMemo, NULL) : NULL;
    char* res = mpay_verify_and_apply((void*)(intptr_t)handle, (uint64_t)ledgerId, (int64_t)scopedOrderId,
                                      memo, (uint64_t)nowSec, (uint64_t)bootCount);
    if (slipMemo && memo) (*env)->ReleaseStringUTFChars(env, slipMemo, memo);
    return consume_rust_str(env, res);
}

JNIEXPORT void JNICALL Java_com_myanmarpay_app_MpayNative_nativeFree(JNIEnv* env, jclass cls, jlong handle) {
    (void)env; (void)cls;
    if (handle != 0) mpay_engine_free((void*)(intptr_t)handle);
}
