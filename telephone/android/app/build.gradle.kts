plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

// La clé qui signe l'application donnée aux écoles (scripts/cle-telephone.sh, docs/TELEPHONE.md).
// Elle n'est jamais dans ce dépôt, qui est public. Sans elle, c'est une application d'essai : un
// autre nom et un autre identifiant, pour ne jamais prendre la place de la vraie, qu'Android
// refuserait ensuite de mettre à jour (D-120).
val cle: String? = System.getenv("PIGMENT_CLE_TELEPHONE")?.ifEmpty { null }

android {
    namespace = "gn.pigment.telephone"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = if (cle != null) "gn.pigment.telephone" else "gn.pigment.telephone.essai"
        manifestPlaceholders["nom"] = if (cle != null) "Pigment" else "Pigment (essai)"
        minSdk = flutter.minSdkVersion
        // 36, et pas plus sans travail : à partir de 37, Android demande à la personne le droit
        // d'atteindre le réseau local (ACCESS_LOCAL_NETWORK), donc le serveur de l'école (D-119).
        targetSdk = 36
        // Uses the version code from pubspec.yaml. When using split APKs, 1000 * ABI_VERSION
        // is added automatically by Flutter. (https://developer.android.com/studio/build/configure-apk-splits#configure-APK-versions)
        // You can force using the value of versionCode by specifying the `-P force-version-code-ignoring-abi=true`
        // flag during build.
        versionCode = flutter.versionCode
        versionName = flutter.versionName
        // Les seuls processeurs pour qui l'application est construite : le lecteur d'image en apporte
        // d'autres, et l'application s'installerait sur un téléphone où elle ne s'ouvre pas.
        (project.findProperty("target-platform") as String?)?.let { pour ->
            val noms = mapOf("android-arm" to "armeabi-v7a", "android-arm64" to "arm64-v8a", "android-x64" to "x86_64")
            ndk.abiFilters.clear()
            ndk.abiFilters += pour.split(",").mapNotNull { noms[it] }
        }
    }

    // Un seul fichier pour tous les téléphones : l'école ne peut pas savoir lequel demande. Les
    // programmes y sont comprimés : deux fois moins à télécharger sur un Wi-Fi faible, et la même
    // place une fois installée, car Android n'en sort que la moitié utile à ce téléphone.
    packaging { jniLibs { useLegacyPackaging = true } }

    if (cle != null) {
        signingConfigs.create("pigment") {
            storeFile = file(cle)
            storePassword = System.getenv("PIGMENT_CLE_MOT_DE_PASSE")
            keyAlias = "pigment"
            keyPassword = System.getenv("PIGMENT_CLE_MOT_DE_PASSE")
        }
    }

    buildTypes {
        all { signingConfig = signingConfigs.getByName(if (cle != null) "pigment" else "debug") }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}
