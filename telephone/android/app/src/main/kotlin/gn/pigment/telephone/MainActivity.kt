package gn.pigment.telephone

import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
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

/** L'application, le coffre de ses fichiers (lib/classeur.dart), le Wi-Fi de l'école (D-119), et sa version. */
class MainActivity : FlutterActivity() {
    private var wifi: Wifi? = null

    override fun onStart() {
        super.onStart()
        wifi?.suivre()
    }

    override fun onStop() {
        wifi?.laisser()
        super.onStop()
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val messager = flutterEngine.dartExecutor.binaryMessenger
        val canal = MethodChannel(messager, "gn.pigment/wifi")
        wifi = Wifi(getSystemService(ConnectivityManager::class.java)) {
            runOnUiThread { canal.invokeMethod("la", null) }
        }
        val version = Version(this)
        MethodChannel(messager, "gn.pigment/application").setMethodCallHandler { appel, reponse ->
            try {
                when (appel.method) {
                    "version" -> reponse.success(version.ici())
                    "dossier" -> reponse.success(version.dossier.path)
                    "garder_allume" -> {
                        val oui = appel.arguments as Boolean
                        window.setFlags(if (oui) FLAG_KEEP_SCREEN_ON else 0, FLAG_KEEP_SCREEN_ON)
                        reponse.success(null)
                    }
                    "installer" -> {
                        version.installer(File(appel.arguments as String))
                        reponse.success(null)
                    }
                    else -> reponse.notImplemented()
                }
            } catch (e: Exception) {
                reponse.error("VERSION", e.javaClass.simpleName, null)
            }
        }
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
 * Le Wi-Fi d'une école n'a souvent pas Internet : Android envoie alors les demandes par les données
 * mobiles, d'où le serveur de l'école ne répond pas. L'application ne parle qu'à lui : par le Wi-Fi,
 * dès qu'il y en a un.
 */
class Wifi(private val reseaux: ConnectivityManager, private val la: () -> Unit) {
    private val suivi = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            reseaux.bindProcessToNetwork(network)
            la()
        }

        override fun onLost(network: Network) {
            if (reseaux.boundNetworkForProcess == network) reseaux.bindProcessToNetwork(null)
        }
    }
    private var suit = false

    fun suivre() {
        if (suit) return
        val tous = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        // Refusé par certains téléphones : l'application marche quand même, par le réseau d'Android.
        suit = try {
            reseaux.registerNetworkCallback(tous, suivi)
            true
        } catch (e: RuntimeException) {
            false
        }
    }

    fun laisser() {
        if (!suit) return
        suit = false
        reseaux.unregisterNetworkCallback(suivi)
        reseaux.bindProcessToNetwork(null)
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
