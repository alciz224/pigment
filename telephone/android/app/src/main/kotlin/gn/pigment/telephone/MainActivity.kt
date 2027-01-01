package gn.pigment.telephone

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import io.flutter.plugin.common.StandardMethodCodec
import java.io.File
import java.io.FileOutputStream
import java.security.KeyStore
import java.security.SecureRandom
import java.security.UnrecoverableKeyException
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/** L'application, et le coffre de ses fichiers (lib/classeur.dart, D-119). */
class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val messager = flutterEngine.dartExecutor.binaryMessenger
        // Jamais sauvegardé chez un tiers ; le chiffrement ne bloque pas l'écran.
        val coffre = Coffre(noBackupFilesDir)
        MethodChannel(
            messager,
            "gn.pigment/coffre",
            StandardMethodCodec.INSTANCE,
            messager.makeBackgroundTaskQueue(),
        ).setMethodCallHandler { appel, reponse ->
            try {
                when (appel.method) {
                    "dossier" -> reponse.success(coffre.dossier.path)
                    "chiffrer" -> reponse.success(coffre.chiffrer(appel.arguments as ByteArray))
                    "dechiffrer" -> reponse.success(coffre.dechiffrer(appel.arguments as ByteArray))
                    else -> reponse.notImplemented()
                }
            } catch (e: AEADBadTagException) {
                // Chiffré avec une clé que ce téléphone n'a plus : perdu pour de bon.
                reponse.error("PERDU", null, null)
            } catch (e: Exception) {
                // Peut-être passager : l'application le dit, et n'écrase rien.
                reponse.error("COFFRE", e.javaClass.simpleName, null)
            }
        }
    }
}

/**
 * Une clé au hasard chiffre les fichiers (AES-GCM) ; elle est elle-même chiffrée par une clé du
 * Keystore d'Android, qui ne sort jamais du téléphone.
 */
class Coffre(val dossier: File) {
    private val fichierDeCle = File(dossier, "cle")
    private val cle: SecretKey by lazy { lireLaCle() ?: nouvelleCle() }

    fun chiffrer(clair: ByteArray) = chiffrer(cle, clair)

    fun dechiffrer(chiffre: ByteArray) = dechiffrer(cle, chiffre)

    /** Rien à la première ouverture, ou quand le Keystore a perdu sa clé : on repart à neuf. */
    private fun lireLaCle(): SecretKey? = try {
        if (fichierDeCle.exists()) {
            SecretKeySpec(dechiffrer(cleDuTelephone(), fichierDeCle.readBytes()), "AES")
        } else {
            null
        }
    } catch (e: AEADBadTagException) {
        null
    } catch (e: UnrecoverableKeyException) {
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(ALIAS)
        null
    }

    private fun nouvelleCle(): SecretKey {
        val octets = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val neuf = File(dossier, "cle.neuf")
        // Sur le disque avant de prendre son nom : une batterie vide ne laisse pas une clé à moitié écrite.
        FileOutputStream(neuf).use {
            it.write(chiffrer(cleDuTelephone(), octets))
            it.fd.sync()
        }
        check(neuf.renameTo(fichierDeCle)) { "clé non gardée" }
        return SecretKeySpec(octets, "AES")
    }

    private fun cleDuTelephone(): SecretKey {
        val keystore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keystore.getKey(ALIAS, null) as SecretKey?)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder(
                    ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            generateKey()
        }
    }

    /** L'IV (12 octets, tiré par le chiffreur) devant le texte chiffré. */
    private fun chiffrer(cle: SecretKey, clair: ByteArray): ByteArray =
        Cipher.getInstance(MODE).run {
            init(Cipher.ENCRYPT_MODE, cle)
            iv + doFinal(clair)
        }

    private fun dechiffrer(cle: SecretKey, chiffre: ByteArray): ByteArray {
        // Plus court que l'IV et le sceau : un fichier abîmé, perdu lui aussi.
        if (chiffre.size < 28) throw AEADBadTagException()
        return Cipher.getInstance(MODE).run {
            init(Cipher.DECRYPT_MODE, cle, GCMParameterSpec(128, chiffre, 0, 12))
            doFinal(chiffre, 12, chiffre.size - 12)
        }
    }

    private companion object {
        const val ALIAS = "pigment"
        const val MODE = "AES/GCM/NoPadding"
    }
}
