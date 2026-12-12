package com.myanmarpay.app
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import java.security.MessageDigest

object CertExtractor {
    @Suppress("DEPRECATION")
    fun getSigningSha256(context: Context, packageName: String): String = try {
        val pm = context.packageManager
        val bytes = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val info = pm.getPackageInfo(packageName, PackageManager.GET_SIGNING_CERTIFICATES)
            val si = info.signingInfo ?: return ""
            val s = if (si.hasMultipleSigners()) si.apkContentsSigners else si.signingCertificateHistory
            s?.firstOrNull()?.toByteArray() ?: return ""
        } else {
            pm.getPackageInfo(packageName, PackageManager.GET_SIGNATURES).signatures?.firstOrNull()?.toByteArray() ?: return ""
        }
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
    } catch (_: Throwable) { "" }
}
