package com.myanmarpay.app
import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.io.FileOutputStream
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

object SnapshotStore {
    private const val KEY_ALIAS = "mpay_snapshot_aes_key"
    private const val FILE_NAME = "mpay_state.enc"
    private const val TMP_FILE_NAME = "mpay_state.enc.tmp"
    private const val IV_LEN = 12

    private fun getOrCreateKey(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val existing = ks.getKey(KEY_ALIAS, null) as? SecretKey
        if (existing != null) return existing
        val spec = KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256).build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    fun saveAtomic(context: Context, plaintextSnapshot: String) {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, getOrCreateKey()) }
        val ct = cipher.doFinal(plaintextSnapshot.toByteArray(Charsets.UTF_8))
        val tmpFile = File(context.filesDir, TMP_FILE_NAME)
        val dstFile = File(context.filesDir, FILE_NAME)
        FileOutputStream(tmpFile).use { fos ->
            fos.write(cipher.iv); fos.write(ct); fos.flush(); fos.fd.sync()
        }
        if (!tmpFile.renameTo(dstFile)) { tmpFile.copyTo(dstFile, overwrite = true); tmpFile.delete() }
    }

    fun load(context: Context): String? {
        val file = File(context.filesDir, FILE_NAME)
        if (!file.exists()) return null
        val bytes = file.readBytes()
        if (bytes.size <= IV_LEN) throw IllegalStateException("Snapshot truncated")
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), GCMParameterSpec(128, bytes.copyOfRange(0, IV_LEN)))
        return String(cipher.doFinal(bytes.copyOfRange(IV_LEN, bytes.size)), Charsets.UTF_8)
    }
}
