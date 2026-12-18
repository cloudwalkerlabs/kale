val workspaceVersion = providers.fileContents(layout.projectDirectory.file("../Cargo.toml")).asText.map { manifest ->
    val workspacePackage = manifest.substringAfter("[workspace.package]", "").substringBefore("\n[")
    val versionLine = Regex("""(?m)^\s*version\s*=\s*"([^"]+)"[ \t]*(?:#.*)?$""")
    versionLine.find(workspacePackage)?.groupValues?.get(1)
        ?: error("Expected a version in [workspace.package] in the root Cargo.toml")
}

version = providers.gradleProperty("speckVersion").orElse(workspaceVersion).get()
