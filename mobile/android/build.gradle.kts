plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.compose.compiler)
    alias(libs.plugins.ksp)
}

android {
    namespace = "com.example.demokit.android"
    compileSdk {
        version =
            release(
                libs.versions.android.compile.sdk.major
                    .get()
                    .toInt(),
            ) {
                minorApiLevel =
                    libs.versions.android.compile.sdk.minor
                        .get()
                        .toInt()
            }
    }

    ndkVersion =
        libs.versions.android.ndk
            .get()

    defaultConfig {
        applicationId = "com.example.demokit"
        minSdk =
            libs.versions.android.min.sdk
                .get()
                .toInt()
        targetSdk =
            libs.versions.android.target.sdk
                .get()
                .toInt()
        versionCode = 1
        versionName = "0.1.0"
    }

    buildFeatures {
        compose = true
    }

    packaging {
        jniLibs.useLegacyPackaging = false
    }

    lint {
        abortOnError = true
        warningsAsErrors = true
        checkDependencies = true
        disable += "NewerVersionAvailable"
        disable += "GradleDependency"
        disable += "AndroidGradlePluginVersion"
    }
}

kotlin {
    jvmToolchain(21)
}

dependencies {
    implementation(project(":shared"))
    implementation(project(":bindings"))
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.appfunctions)
    implementation(libs.kotlinx.coroutines.core)
    ksp(libs.androidx.appfunctions.compiler)
}
