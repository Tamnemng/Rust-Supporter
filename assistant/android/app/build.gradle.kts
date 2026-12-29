import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val signing = Properties().apply {
    val f = rootProject.file("keystore.properties")
    if (f.exists()) f.inputStream().use { load(it) }
}

android {
    namespace = "vn.deskdive.phone"
    compileSdk = 36
    defaultConfig {
        applicationId = "vn.deskdive.phone"
        minSdk = 26
        targetSdk = 35
        versionCode = 15
        versionName = "0.9.0"
    }
    if (signing.isNotEmpty()) {
        signingConfigs.create("own") {
            storeFile = file(signing.getProperty("file"))
            storePassword = signing.getProperty("password")
            keyAlias = "deskdive"
            keyPassword = signing.getProperty("password")
        }
    }
    buildTypes.getByName("release") {
        isMinifyEnabled = false
        signingConfig = signingConfigs.findByName("own")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions.unitTests.isIncludeAndroidResources = true
    // Drawing every screen takes more than the usual 512 MB.
    testOptions.unitTests.all { it.maxHeapSize = "2g"; it.maxParallelForks = 3 }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    // The scanner needs AndroidX but does not declare it.
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.recyclerview:recyclerview:1.2.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.16")
}
