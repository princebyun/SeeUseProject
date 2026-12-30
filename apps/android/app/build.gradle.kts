import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

// The release signing key stays outside the repository. Without it (as on CI) the release APK is
// built unsigned, so an APK with a wrong signature can not be handed out by mistake.
val releaseSigningFile =
    File(System.getProperty("user.home"), ".android/usagepulse-release.properties")

android {
    namespace = "com.usagepulse.android"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.usagepulse.android"
        minSdk = 26
        targetSdk = 35
        versionCode = 16
        versionName = "0.2.14"
    }

    signingConfigs {
        if (releaseSigningFile.isFile) {
            val values = Properties().apply { releaseSigningFile.reader().use(::load) }
            create("release") {
                storeFile = releaseSigningFile.resolveSibling(values.getProperty("storeFile"))
                storePassword = values.getProperty("storePassword")
                keyAlias = values.getProperty("keyAlias")
                keyPassword = values.getProperty("storePassword")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = signingConfigs.findByName("release")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        compose = true
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }
}

dependencies {
    val composeBom = platform(libs.compose.bom)
    implementation(composeBom)
    testImplementation(composeBom)

    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.viewmodel.compose)

    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.graphics)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.material.icons.extended)

    // Jetpack Glance Home Screen Widgets (2x1 Compact & 4x2 Detailed)
    implementation(libs.androidx.glance.appwidget)
    implementation(libs.androidx.glance.material3)

    // Android Keystore + EncryptedSharedPreferences for isolated ProviderAccount secrets
    implementation(libs.androidx.security.crypto)

    // HTTP & JSON Serialization & Coroutines
    implementation(libs.okhttp)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.kotlinx.coroutines.android)

    // Background Periodic Quota Polling & Reset Alerts
    implementation(libs.androidx.work.runtime.ktx)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
}
