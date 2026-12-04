-- Initial SQLite schema for Negentropy local appliance

CREATE TABLE IF NOT EXISTS images (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    distro TEXT NOT NULL,
    base_image TEXT NOT NULL,
    variant TEXT NOT NULL,
    packages_json TEXT NOT NULL,
    extra_containerfile_lines TEXT,
    status TEXT NOT NULL,
    error_message TEXT,
    oci_ref TEXT NOT NULL,
    artifact_dir TEXT NOT NULL,
    kernel_path TEXT,
    initrd_path TEXT,
    squashfs_path TEXT,
    kernel_sha256 TEXT,
    initrd_sha256 TEXT,
    squashfs_sha256 TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS profiles (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    image_id TEXT NOT NULL REFERENCES images(id) ON DELETE CASCADE,
    boot_mode TEXT NOT NULL,
    cloud_config_yaml TEXT NOT NULL,
    extra_kernel_cmdline TEXT,
    is_default INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS nodes (
    mac_address TEXT PRIMARY KEY NOT NULL,
    hostname TEXT,
    arch TEXT NOT NULL,
    last_ip TEXT,
    assigned_profile_id TEXT REFERENCES profiles(id) ON DELETE SET NULL,
    boot_stage TEXT NOT NULL,
    last_seen_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
