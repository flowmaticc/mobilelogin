plugins {
    id("com.android.application")
}

// Versión: la fija la publicación (VERSION_NAME / VERSION_CODE); en local, 0.1.0-dev.
val versionNameEnv: String = System.getenv("VERSION_NAME") ?: "0.1.0-dev"
val versionCodeEnv: Int = System.getenv("VERSION_CODE")?.toIntOrNull() ?: 1

// Firma de publicación: solo si las variables existen (CI con secretos de GitHub).
// La clave NUNCA está en el repositorio.
val releaseKeystore: String? = System.getenv("MOBILELOGIN_KEYSTORE")

android {
    namespace = "org.mobilelogin.app"
    compileSdk = 37

    defaultConfig {
        applicationId = "org.mobilelogin.app"
        // Android 10 o superior (en Android 10 se usa la API antigua de autenticación por operación).
        minSdk = 29
        targetSdk = 37
        versionCode = versionCodeEnv
        versionName = versionNameEnv
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = System.getenv("MOBILELOGIN_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("MOBILELOGIN_KEY_ALIAS")
                keyPassword = System.getenv("MOBILELOGIN_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        debug {
            // La app de depuración se instala AL LADO de la oficial (otro nombre de paquete y otra firma): se puede probar en un
            // móvil real sin tocar la app instalada ni sus claves. Con un PC de pruebas (mobilelogind --allow-unattested).
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
        release {
            isMinifyEnabled = false
            if (releaseKeystore != null) signingConfig = signingConfigs.getByName("release")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    // Librerías externas: lector de QR (Apache-2.0) y firmas Ed25519; ninguna es un servicio de Google.
    implementation("com.google.zxing:core:3.6.0")
    // Firmas Ed25519 en Android 10-12 (el sistema solo las trae desde Android 13). CC0, sin dependencias, ~100 KB.
    implementation("net.i2p.crypto:eddsa:0.3.0")
}
