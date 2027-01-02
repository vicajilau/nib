plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

// Release builds are signed with the key whose location and passwords come from the
// environment (the release workflow sets them from repository secrets). Without them, such as
// on a developer machine, the debug key is used so `flutter run --release` still works.
val releaseKeystore: String? = System.getenv("NIB_KEYSTORE_FILE")

android {
    namespace = "dev.victorcarreras.nib"
    // androidx.core 1.20 needs the Android 37 APIs to compile against; Flutter still says 36.
    compileSdk = maxOf(flutter.compileSdkVersion, 37)
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        // TODO: Specify your own unique Application ID (https://developer.android.com/studio/build/application-id.html).
        applicationId = "dev.victorcarreras.nib"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        minSdk = flutter.minSdkVersion
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = System.getenv("NIB_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("NIB_KEY_ALIAS")
                keyPassword = System.getenv("NIB_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.getByName(
                if (releaseKeystore != null) "release" else "debug"
            )
        }
    }
}

dependencies {
    // The provider that hands the images copied on the computer to the app that pastes them.
    implementation("androidx.core:core:1.20.0")
    testImplementation("junit:junit:4.13.2")
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}
