import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

fun resolveSigningProps(): Properties? {
    val envPath = System.getenv("ANDROID_KEYSTORE_PATH")?.takeIf { it.isNotBlank() }
    val envStorePass = System.getenv("ANDROID_KEYSTORE_PASSWORD")?.takeIf { it.isNotBlank() }
    val envAlias = System.getenv("ANDROID_KEY_ALIAS")?.takeIf { it.isNotBlank() }
    val envKeyPass = System.getenv("ANDROID_KEY_PASSWORD")?.takeIf { it.isNotBlank() }
    if (envPath != null && envStorePass != null && envAlias != null && envKeyPass != null && file(envPath).isFile) {
        return Properties().apply {
            setProperty("storeFile", envPath)
            setProperty("storePassword", envStorePass)
            setProperty("keyAlias", envAlias)
            setProperty("keyPassword", envKeyPass)
        }
    }
    val candidates = listOfNotNull(
        rootProject.file("keystore.properties"),
        System.getenv("LOCALAPPDATA")?.let { file("$it/Android/signing/keystore.properties") },
        System.getenv("HOME")?.let { file("$it/.config/music-player-signing/keystore.properties") },
    )
    val found = candidates.firstOrNull { it.isFile } ?: return null
    val props = Properties().apply { found.inputStream().use { load(it) } }
    val storeFile = props.getProperty("storeFile")?.takeIf { it.isNotBlank() } ?: return null
    return if (file(storeFile).isFile) props else null
}

val releaseSigningProps = resolveSigningProps()

android {
    namespace = "com.oniolivvs.musicplayer"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.oniolivvs.musicplayer"
        minSdk = 26
        targetSdk = 35
        versionCode = 253
        versionName = "0.25.1"

        val googleClientId = (System.getenv("MUSIC_PLAYER_GOOGLE_CLIENT_ID") ?: "").replace("\"", "\\\"")
        val googleClientSecret = (System.getenv("MUSIC_PLAYER_GOOGLE_CLIENT_SECRET") ?: "").replace("\"", "\\\"")
        buildConfigField("String", "GOOGLE_CLIENT_ID", "\"$googleClientId\"")
        buildConfigField("String", "GOOGLE_CLIENT_SECRET", "\"$googleClientSecret\"")

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        vectorDrawables {
            useSupportLibrary = true
        }
    }

    if (releaseSigningProps != null) {
        signingConfigs {
            create("release") {
                storeFile = file(releaseSigningProps.getProperty("storeFile"))
                storePassword = releaseSigningProps.getProperty("storePassword")
                keyAlias = releaseSigningProps.getProperty("keyAlias")
                keyPassword = releaseSigningProps.getProperty("keyPassword")
                enableV1Signing = true
                enableV2Signing = true
                enableV3Signing = true
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            if (releaseSigningProps != null) {
                signingConfig = signingConfigs.getByName("release")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        debug {
            applicationIdSuffix = ""
            isDebuggable = true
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
        buildConfig = true
    }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.12.01")
    implementation(composeBom)
    androidTestImplementation(composeBom)

    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")
    implementation("androidx.activity:activity-compose:1.9.3")

    // Jetpack Compose + Material 3 + Icons
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")

    // AndroidX Media3 (ExoPlayer + MediaSessionService + OkHttp DataSource)
    val media3Version = "1.5.1"
    implementation("androidx.media3:media3-exoplayer:$media3Version")
    implementation("androidx.media3:media3-exoplayer-hls:$media3Version")
    implementation("androidx.media3:media3-session:$media3Version")
    implementation("androidx.media3:media3-datasource-okhttp:$media3Version")
    implementation("androidx.media3:media3-common:$media3Version")

    // Networking, Serialization, Coroutines, Images, Dynamic Palette
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.7.3")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-guava:1.9.0")
    implementation("io.coil-kt:coil-compose:2.7.0")
    implementation("androidx.palette:palette-ktx:1.0.0")

    // Unit tests
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.9.0")
    debugImplementation("androidx.compose.ui:ui-tooling")
}
