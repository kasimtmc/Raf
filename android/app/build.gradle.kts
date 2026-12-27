import java.util.Properties
import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    id("com.android.application")
}

// Raf on Android: KompozActivity (the `:kompoz` module) showing the app's library, libraf.so — the workspace's
// `raf` crate (app/) built as a cdylib by cargo-ndk for each ABI (`cargoNdk` below), from the Cargo workspace one
// folder up.
val kompozrWorkspace: File = rootProject.file("..").canonicalFile
val rustAbis: List<String> =
    providers.gradleProperty("kompozr.abis").get().split(',').map(String::trim).filter(String::isNotEmpty)
// (settings.gradle.kts reads the same property to find the KompozR modules the crate links)
val rustCrate: String = providers.gradleProperty("kompozr.crate").orElse("raf").get()
val rustLibrary: String = rustCrate.replace('-', '_')
// VERSION at the repository's root, for every platform; the code grows with it (0.1.0 -> 100), as Sergi's.
val appVersion: String = rootProject.file("../VERSION").readText().trim()
val appVersionCode: Int = appVersion.split(".").map { it.takeWhile(Char::isDigit).toInt() }
    .let { (major, minor, patch) -> major * 10000 + minor * 100 + patch }
val minSdkLevel = 30
val ndkRelease = "29.0.14206865"

android {
    namespace = "com.plyg.raf"
    compileSdk {
        version = release(36)
    }
    ndkVersion = ndkRelease

    defaultConfig {
        applicationId = "com.plyg.raf"
        manifestPlaceholders["kompozrLibrary"] = rustLibrary
        manifestPlaceholders["kompozrLabel"] = "Raf"
        minSdk = minSdkLevel
        targetSdk = 36
        versionCode = appVersionCode
        versionName = appVersion
        ndk {
            abiFilters += rustAbis
        }
    }

    // Signing, debug and release alike, with Konrul's key, which all of plyGround's apps share (a signature permission,
    // com.plyg.permission.AIRLINK_API, joins them): from the environment (CI secrets) RAF_KEYSTORE (the .jks file),
    // RAF_KEYSTORE_PASSWORD, RAF_KEY_ALIAS, RAF_KEY_PASSWORD; or else on this computer from
    // ~/.android-keys/plyground.properties (storeFile, storePassword, keyAlias, keyPassword; never in a repository).
    // Without either a release build is unsigned and a debug one takes Android's debug key.
    val local = Properties().apply {
        File(System.getProperty("user.home"), ".android-keys/plyground.properties").takeIf { it.isFile }
            ?.inputStream()?.use { load(it) }
    }
    fun key(env: String, prop: String): String? =
        System.getenv(env)?.takeIf { it.isNotEmpty() } ?: local.getProperty(prop)?.takeIf { it.isNotEmpty() }
    val keystore = key("RAF_KEYSTORE", "storeFile")
        ?.let { File(it.replaceFirst(Regex("^~"), System.getProperty("user.home"))) }?.takeIf { it.isFile }
    val keystorePassword = key("RAF_KEYSTORE_PASSWORD", "storePassword")
    signingConfigs {
        if (keystore != null && keystorePassword != null) create("konrul") {
            storeFile = keystore
            storePassword = keystorePassword
            keyAlias = key("RAF_KEY_ALIAS", "keyAlias")
            keyPassword = key("RAF_KEY_PASSWORD", "keyPassword") ?: keystorePassword
        }
    }
    val konrulKey = signingConfigs.findByName("konrul")
    buildTypes {
        debug {
            if (konrulKey != null) signingConfig = konrulKey
        }
        release {
            if (konrulKey != null) signingConfig = konrulKey
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    // (KompozR's modules the app's crate links: `:kompoz` and those of the KompozR libraries it added — the settings
    // find them from its Cargo.toml's features, so adding a library to the crate adds its module here)
    @Suppress("UNCHECKED_CAST")
    for (module in gradle.extra["kompozrModules"] as List<String>) {
        implementation(project(module))
    }
}

/**
 * The app's Rust library for each ABI: `cargo ndk … rustc -p raf --lib --crate-type cdylib` (the crate is an
 * rlib for the desktop's program and tests; only here a cdylib), each `.so` put where AGP packs it. Cargo knows
 * what is up to date: it runs each build (in a second when nothing changed).
 */
abstract class CargoNdk : DefaultTask() {
    @get:Input abstract val abis: ListProperty<String>
    @get:Input abstract val crate: Property<String>
    @get:Input abstract val profile: Property<String>
    @get:Input abstract val workspace: Property<String>
    @get:Input abstract val ndkDirectory: Property<String>
    @get:Input abstract val platform: Property<Int>
    @get:OutputDirectory abstract val output: DirectoryProperty
    @get:Inject abstract val exec: ExecOperations

    @TaskAction
    fun build() {
        val out = output.get().asFile
        out.deleteRecursively()
        val cargo = mutableListOf("ndk")
        abis.get().forEach { cargo += listOf("-t", it) }
        cargo += listOf("--platform", platform.get().toString(), "rustc", "-p", crate.get(), "--lib")
        cargo += listOf("--crate-type", "cdylib", "--profile", profile.get())
        exec.exec {
            workingDir = File(workspace.get())
            executable = "cargo"
            args(cargo)
            environment("ANDROID_NDK_HOME", ndkDirectory.get())
        }
        val target = System.getenv("CARGO_TARGET_DIR")?.let(::File) ?: File(workspace.get(), "target")
        val profileDir = if (profile.get() == "dev") "debug" else profile.get()
        val triples = mapOf(
            "arm64-v8a" to "aarch64-linux-android",
            "x86_64" to "x86_64-linux-android",
            "armeabi-v7a" to "armv7-linux-androideabi",
            "x86" to "i686-linux-android",
        )
        for (abi in abis.get()) {
            val triple = triples[abi] ?: throw GradleException("no Rust target for the ABI $abi")
            val library = "lib${crate.get().replace('-', '_')}.so"
            val built = File(target, "$triple/$profileDir/$library")
            if (!built.isFile) throw GradleException("cargo-ndk left no $built")
            built.copyTo(File(out, "$abi/$library"), overwrite = true)
        }
    }
}

val cargoNdk = tasks.register<CargoNdk>("cargoNdk") {
    abis.set(rustAbis)
    crate.set(rustCrate)
    profile.set(providers.gradleProperty("kompozr.cargoProfile"))
    workspace.set(kompozrWorkspace.path)
    ndkDirectory.set(androidComponents.sdkComponents.sdkDirectory.map { it.dir("ndk/$ndkRelease").asFile.path })
    platform.set(minSdkLevel)
    output.set(layout.buildDirectory.dir("rustJniLibs"))
    outputs.upToDateWhen { false }
}

androidComponents {
    onVariants { variant ->
        variant.sources.jniLibs?.addGeneratedSourceDirectory(cargoNdk, CargoNdk::output)
    }
}
