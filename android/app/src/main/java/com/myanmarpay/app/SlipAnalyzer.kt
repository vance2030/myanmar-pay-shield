package com.myanmarpay.app
import android.content.Context
import android.media.ExifInterface
import android.net.Uri
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.latin.TextRecognizerOptions

object SlipAnalyzer {
    private val recognizer = TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS)
    private val scanner = BarcodeScanning.getClient()

    fun analyzeUri(context: Context, uri: Uri, onDone: (summary: String) -> Unit) {
        try {
            val softFlags = mutableListOf<String>()
            try {
                context.contentResolver.openInputStream(uri)?.use { stream ->
                    val exif = ExifInterface(stream)
                    val sw = exif.getAttribute(ExifInterface.TAG_SOFTWARE)
                    if (!sw.isNullOrBlank()) softFlags.add("SOFT_FLAG_EDIT_SW:$sw")
                }
            } catch (_: Throwable) {}

            val image = InputImage.fromFilePath(context, uri)
            recognizer.process(image)
                .addOnSuccessListener { visionText ->
                    val ocrText = visionText.text
                    scanner.process(image)
                        .addOnSuccessListener { barcodes ->
                            val qrText = barcodes.mapNotNull { it.rawValue }.joinToString("\n")
                            val combined = if (qrText.isBlank()) ocrText else "$ocrText\n$qrText"
                            val res = EngineCoordinator.checkSlipOcr(context, combined, null)
                            val flagStr = if (softFlags.isEmpty()) "FORENSICS:OK" else softFlags.joinToString(",")
                            onDone("$flagStr\n$res")
                        }
                        .addOnFailureListener {
                            val res = EngineCoordinator.checkSlipOcr(context, ocrText, null)
                            onDone("OCR_ONLY\n$res")
                        }
                }
                .addOnFailureListener { e -> onDone("OCR_ERROR: ${e.message}") }
        } catch (t: Throwable) {
            onDone("IMAGE_READ_ERROR: ${t.message}")
        }
    }
}
