package gn.pigment.telephone

import android.app.Activity
import android.content.Intent
import android.os.Build
import androidx.core.content.FileProvider
import java.io.File

/**
 * La version de cette application, et la suivante à installer (lib/mise_a_jour.dart, D-120). Android
 * demande toujours à la personne, et refuse un fichier qui n'est pas signé par la même clé que
 * l'application en place : un fichier glissé par quelqu'un d'autre sur le Wi-Fi ne passe pas.
 */
class Version(private val activite: Activity) {
    /** À part : ce dossier seul se montre à l'installateur d'Android, le temps d'une installation. */
    val dossier = File(activite.cacheDir, "versions").apply { mkdirs() }

    fun ici(): Map<String, Any?> {
        val p = activite.packageManager.getPackageInfo(activite.packageName, 0)
        val numero = if (Build.VERSION.SDK_INT >= 28) {
            p.longVersionCode
        } else {
            @Suppress("DEPRECATION")
            p.versionCode.toLong()
        }
        return mapOf("numero" to numero, "nom" to p.versionName)
    }

    fun installer(fichier: File) {
        // Un fichier abîmé, ou une autre application : autant le savoir avant de déranger la personne.
        val p = activite.packageManager.getPackageArchiveInfo(fichier.path, 0)
        check(p?.packageName == activite.packageName) { "fichier illisible" }
        val adresse = FileProvider.getUriForFile(activite, "${activite.packageName}.versions", fichier)
        activite.startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(adresse, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}
