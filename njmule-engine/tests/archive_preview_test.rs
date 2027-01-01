// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for gap-aware archive listing (ZIP, TAR, TAR.GZ, RAR v4/v5, 7z, ISO 9660),
//! non-destructive archive recovery (`<stem>-rec.<ext>`), and the REST API endpoints.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::Path;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use flate2::Compression;
use flate2::write::GzEncoder;
use njmule_engine::api::download_info::PreviewTarget;
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::archive_listing::{self, ArchiveKind};
use njmule_engine::files::archive_recovery;
use njmule_engine::persist::preferences_codec;
use njmule_engine::remote::remote_api::{self, Caller};
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::watch;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;

use crate::api_samples;
use crate::fake_engine::FakeEngine;

fn build_sample_zip(path: &Path) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        writer.start_file("docs/readme.txt", opts).unwrap();
        writer.write_all(b"Hello from njMule archive listing!").unwrap();
        writer.start_file("media/track.bin", opts).unwrap();
        writer.write_all(&vec![0xAB; 4096]).unwrap();
        writer.finish().unwrap();
    }
    let bytes = buf.into_inner();
    fs::write(path, &bytes).unwrap();
    bytes
}

fn build_sample_tar_bytes() -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (name, payload) in [("alpha.txt", b"first file payload".as_slice()), ("beta.bin", &[0x55; 2048])] {
        let mut header = tar::Header::new_gnu();
        header.set_size(payload.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, name, payload).unwrap();
    }
    builder.into_inner().unwrap()
}

fn build_sample_rar4_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"Rar!\x1A\x07\x00");
    // Main archive header (type 0x73, size 13).
    out.extend_from_slice(&[0x00, 0x00, 0x73, 0x00, 0x00, 13, 0, 0, 0, 0, 0, 0, 0]);
    // File header (type 0x74) for "sample.txt" with 12-byte payload.
    let name = b"sample.txt";
    let payload = b"rar4-content";
    let head_size = (32 + name.len()) as u16;
    let mut fh = vec![0u8; usize::from(head_size)];
    fh[2] = 0x74;
    fh[3..5].copy_from_slice(&0x8000u16.to_le_bytes()); // LONG_BLOCK
    fh[5..7].copy_from_slice(&head_size.to_le_bytes());
    fh[7..11].copy_from_slice(&(payload.len() as u32).to_le_bytes()); // pack_size
    fh[11..15].copy_from_slice(&(payload.len() as u32).to_le_bytes()); // unp_size
    fh[16..20].copy_from_slice(&0x12345678u32.to_le_bytes()); // crc
    fh[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
    fh[32..32 + name.len()].copy_from_slice(name);
    out.extend_from_slice(&fh);
    out.extend_from_slice(payload);
    // End of archive (type 0x7B, size 7).
    out.extend_from_slice(&[0x00, 0x00, 0x7B, 0x00, 0x00, 7, 0]);
    out
}

fn push_vint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn build_sample_rar5_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"Rar!\x1A\x07\x01\x00");
    // Main header (type 1, flags 0, archive_flags 0).
    let main_body = vec![1u8, 0, 0];
    out.extend_from_slice(&0u32.to_le_bytes());
    push_vint(&mut out, main_body.len() as u64);
    out.extend_from_slice(&main_body);

    // File header (type 2, flags 0x02 = has data).
    let name = b"movie.mkv";
    let payload = b"rar5-payload-bytes";
    let mut body = Vec::new();
    push_vint(&mut body, 2); // header_type = File
    push_vint(&mut body, 0x02); // header_flags = data area present
    push_vint(&mut body, payload.len() as u64); // data_size
    push_vint(&mut body, 0x04); // file_flags = CRC present
    push_vint(&mut body, payload.len() as u64); // unpacked size
    push_vint(&mut body, 0); // attributes
    body.extend_from_slice(&0xAABBCCDDu32.to_le_bytes()); // crc
    push_vint(&mut body, 0); // compression info
    push_vint(&mut body, 0); // host os
    push_vint(&mut body, name.len() as u64);
    body.extend_from_slice(name);
    out.extend_from_slice(&0u32.to_le_bytes());
    push_vint(&mut out, body.len() as u64);
    out.extend_from_slice(&body);
    out.extend_from_slice(payload);

    // End of archive header (type 5, flags 0, end_flags 0).
    let end_body = vec![5u8, 0, 0];
    out.extend_from_slice(&0u32.to_le_bytes());
    push_vint(&mut out, end_body.len() as u64);
    out.extend_from_slice(&end_body);
    out
}

fn build_sample_7z_bytes() -> Vec<u8> {
    // Signature header (32 bytes) followed by an uncompressed kHeader (0x01) -> kFilesInfo (0x05).
    let mut header = Vec::new();
    header.push(0x01); // kHeader
    header.push(0x05); // kFilesInfo
    header.push(2); // 2 entries
    // kName (0x11)
    let mut name_data = vec![0u8]; // external = 0
    for name in ["readme.md", "folder"] {
        for unit in name.encode_utf16() {
            name_data.extend_from_slice(&unit.to_le_bytes());
        }
        name_data.extend_from_slice(&0u16.to_le_bytes());
    }
    header.push(0x11);
    header.push(name_data.len() as u8);
    header.extend_from_slice(&name_data);
    // kEmptyStream (0x0E): bit 0 = false, bit 1 = true (0x40)
    header.push(0x0E);
    header.push(1);
    header.push(0x40);
    header.push(0x00); // end of FilesInfo
    header.push(0x00); // end of Header

    let mut out = vec![0u8; 32];
    out[0..6].copy_from_slice(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]);
    out[12..20].copy_from_slice(&0u64.to_le_bytes()); // NextHeaderOffset = 0
    out[20..28].copy_from_slice(&(header.len() as u64).to_le_bytes()); // NextHeaderSize
    out.extend_from_slice(&header);
    out
}

fn build_sample_iso_bytes() -> Vec<u8> {
    const SECTOR: usize = 2048;
    // 19 sectors: 0..15 empty, 16 PVD, 17 root dir, 18 file payload.
    let mut iso = vec![0u8; 19 * SECTOR];
    let pvd = &mut iso[16 * SECTOR..17 * SECTOR];
    pvd[0] = 1; // Primary Volume Descriptor
    pvd[1..6].copy_from_slice(b"CD001");
    pvd[6] = 1;
    pvd[128..130].copy_from_slice(&(SECTOR as u16).to_le_bytes()); // logical block size
    // Root directory record at offset 156 (extent = 17, len = 2048).
    pvd[156] = 34;
    pvd[156 + 2..156 + 6].copy_from_slice(&17u32.to_le_bytes());
    pvd[156 + 10..156 + 14].copy_from_slice(&(SECTOR as u32).to_le_bytes());
    pvd[156 + 25] = 0x02;
    pvd[156 + 32] = 1;
    pvd[156 + 33] = 0x00;

    // Root directory entry for "INSTALL.TXT;1" at extent 18, size 24.
    let dir = &mut iso[17 * SECTOR..18 * SECTOR];
    let name = b"INSTALL.TXT;1";
    let rec_len = 33 + name.len() + usize::from((33 + name.len()) % 2 == 1);
    dir[0] = rec_len as u8;
    dir[2..6].copy_from_slice(&18u32.to_le_bytes());
    dir[10..14].copy_from_slice(&24u32.to_le_bytes());
    dir[25] = 0x00;
    dir[32] = name.len() as u8;
    dir[33..33 + name.len()].copy_from_slice(name);

    iso[18 * SECTOR..18 * SECTOR + 24].copy_from_slice(b"ISO 9660 sample content!");
    iso
}

#[test]
fn should_list_and_recover_zip_complete_and_partial_without_modifying_part_file() {
    let temp = TempDir::new().unwrap();
    let zip_path = temp.path().join("bundle.zip");
    let original = build_sample_zip(&zip_path);

    // Full ZIP listing uses Central Directory.
    let full = archive_listing::inspect_archive(&zip_path, "bundle.zip", original.len() as u64, &[]).unwrap();
    assert_eq!(full.kind, ArchiveKind::Zip);
    assert!(!full.partial);
    assert_eq!(full.entries.len(), 2);
    assert_eq!(full.entries[0].name, "docs/readme.txt");
    assert!(full.entries.iter().all(|e| e.complete));

    // Mark the tail (Central Directory + part of second file) as missing.
    let gap_start = (original.len() - 1024) as u64;
    let missing = [(gap_start, original.len() as u64)];
    let partial = archive_listing::inspect_archive(&zip_path, "bundle.zip", original.len() as u64, &missing).unwrap();
    assert_eq!(partial.kind, ArchiveKind::Zip);
    assert!(partial.partial);
    assert_eq!(partial.entries.len(), 2);
    assert!(partial.entries[0].complete);
    assert!(!partial.entries[1].complete);

    // Non-destructive recovery builds bundle-rec.zip containing the intact first entry.
    let out_dir = temp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let report =
        archive_recovery::recover_archive(&zip_path, &out_dir, "bundle.zip", original.len() as u64, &missing).unwrap();
    assert_eq!(report.kind, ArchiveKind::Zip);
    assert_eq!(report.file_name, "bundle-rec.zip");
    assert_eq!(report.recovered_entries, 1);
    assert_eq!(report.skipped_entries, 1);
    assert!(report.output_path.exists());

    // Source file must remain completely untouched.
    assert_eq!(fs::read(&zip_path).unwrap(), original);

    // Recovered ZIP opens cleanly with zip::ZipArchive and holds the intact content.
    let mut rec_zip = zip::ZipArchive::new(File::open(&report.output_path).unwrap()).unwrap();
    assert_eq!(rec_zip.len(), 1);
    let mut content = String::new();
    rec_zip.by_name("docs/readme.txt").unwrap().read_to_string(&mut content).unwrap();
    assert_eq!(content, "Hello from njMule archive listing!");
}

#[test]
fn should_tell_which_missing_bytes_a_listing_waits_for() {
    let dir = TempDir::new().unwrap();
    let zip = build_sample_zip(&dir.path().join("made.zip"));
    let iso = build_sample_iso_bytes();
    let seven = build_sample_7z_bytes();
    let sizes = |data: &[u8]| data.len() as u64;
    let directory = zip.windows(4).position(|bytes| bytes == b"PK\x01\x02").unwrap() as u64;
    for (name, data, missing, needs) in [
        // Nothing of it yet: the first bytes tell what it is, the last ones of a ZIP what it holds.
        ("new.zip", &zip, vec![(0, sizes(&zip))], vec![(0, 512.min(sizes(&zip))), (0, sizes(&zip))]),
        ("cut.zip", &zip, vec![(directory, directory + 10)], vec![(directory, directory + 10)]),
        ("whole.zip", &zip, vec![], vec![]),
        ("new.rar", &vec![0; 4096], vec![(0, 4096)], vec![(0, 512), (0, 8)]),
        ("image.iso", &iso, vec![(18 * 2048, sizes(&iso))], vec![]),
        ("image.iso", &iso, vec![(17 * 2048, 18 * 2048)], vec![(17 * 2048, 18 * 2048)]),
        ("end.7z", &seven, vec![(32, sizes(&seven))], vec![(32, sizes(&seven))]),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, data).unwrap();

        let listing = archive_listing::inspect_archive(&path, name, sizes(data), &missing).unwrap();

        assert_eq!(listing.needs, needs, "{name} without {missing:?}");
    }
}

#[test]
fn should_tell_an_archive_that_encrypts_the_names_of_its_files() {
    let dir = TempDir::new().unwrap();
    let (mut rar4, mut rar5) = (build_sample_rar4_bytes(), build_sample_rar5_bytes());
    // The flag of encrypted headers in the main header of RAR 4; the encryption header in the place of it in RAR 5.
    rar4[10] |= 0x80;
    rar5[13] = 4;
    // A packed header of 7z, which names the method of its encryption.
    let mut seven = build_sample_7z_bytes();
    let header = 32 + u64::from_le_bytes(seven[12..20].try_into().unwrap()) as usize;
    seven[header] = 0x17;
    seven[header + 4..header + 8].copy_from_slice(&[0x06, 0xF1, 0x07, 0x01]);
    for (name, data, encrypted) in [
        ("four.rar", rar4, true),
        ("five.rar", rar5, true),
        ("packed.7z", seven, true),
        ("four.rar", build_sample_rar4_bytes(), false),
        ("five.rar", build_sample_rar5_bytes(), false),
        ("plain.7z", build_sample_7z_bytes(), false),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, &data).unwrap();

        let listing = archive_listing::inspect_archive(&path, name, data.len() as u64, &[]).unwrap();

        assert_eq!(listing.headers_encrypted, encrypted, "{name}");
        assert_eq!(listing.entries.is_empty(), encrypted, "{name}");
    }
}

#[test]
fn should_list_and_recover_tar_targz_rar4_rar5_7z_and_iso() {
    let temp = TempDir::new().unwrap();
    let out_dir = temp.path().join("recovered");
    fs::create_dir_all(&out_dir).unwrap();

    // TAR & partial TAR recovery
    let tar_bytes = build_sample_tar_bytes();
    let tar_path = temp.path().join("pack.tar");
    fs::write(&tar_path, &tar_bytes).unwrap();
    let tar_full = archive_listing::inspect_archive(&tar_path, "pack.tar", tar_bytes.len() as u64, &[]).unwrap();
    assert_eq!(tar_full.kind, ArchiveKind::Tar);
    assert_eq!(tar_full.entries.len(), 2);
    let tar_missing = [(1536u64, tar_bytes.len() as u64)];
    let tar_rec =
        archive_recovery::recover_archive(&tar_path, &out_dir, "pack.tar", tar_bytes.len() as u64, &tar_missing)
            .unwrap();
    assert_eq!(tar_rec.file_name, "pack-rec.tar");
    assert_eq!(tar_rec.recovered_entries, 1);
    let mut parsed_rec_tar = tar::Archive::new(File::open(&tar_rec.output_path).unwrap());
    assert_eq!(parsed_rec_tar.entries().unwrap().count(), 1);

    // TAR.GZ listing
    let tgz_path = temp.path().join("pack.tar.gz");
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    gz.write_all(&tar_bytes).unwrap();
    let tgz_bytes = gz.finish().unwrap();
    fs::write(&tgz_path, &tgz_bytes).unwrap();
    let tgz_listing = archive_listing::inspect_archive(&tgz_path, "pack.tar.gz", tgz_bytes.len() as u64, &[]).unwrap();
    assert_eq!(tgz_listing.kind, ArchiveKind::Tar);
    assert_eq!(tgz_listing.entries.len(), 2);

    // RAR v4 listing & recovery
    let rar4_bytes = build_sample_rar4_bytes();
    let rar4_path = temp.path().join("old.rar");
    fs::write(&rar4_path, &rar4_bytes).unwrap();
    let rar4 = archive_listing::inspect_archive(&rar4_path, "old.rar", rar4_bytes.len() as u64, &[]).unwrap();
    assert_eq!(rar4.kind, ArchiveKind::Rar);
    assert_eq!(rar4.entries.len(), 1);
    assert_eq!(rar4.entries[0].name, "sample.txt");
    let rar4_rec =
        archive_recovery::recover_archive(&rar4_path, &out_dir, "old.rar", rar4_bytes.len() as u64, &[]).unwrap();
    assert_eq!(rar4_rec.recovered_entries, 1);

    // RAR v5 listing & recovery
    let rar5_bytes = build_sample_rar5_bytes();
    let rar5_path = temp.path().join("modern.rar");
    fs::write(&rar5_path, &rar5_bytes).unwrap();
    let rar5 = archive_listing::inspect_archive(&rar5_path, "modern.rar", rar5_bytes.len() as u64, &[]).unwrap();
    assert_eq!(rar5.kind, ArchiveKind::Rar);
    assert_eq!(rar5.entries.len(), 1);
    assert_eq!(rar5.entries[0].name, "movie.mkv");
    let rar5_rec =
        archive_recovery::recover_archive(&rar5_path, &out_dir, "modern.rar", rar5_bytes.len() as u64, &[]).unwrap();
    assert_eq!(rar5_rec.recovered_entries, 1);

    // 7z full & missing trailer
    let sz_bytes = build_sample_7z_bytes();
    let sz_path = temp.path().join("data.7z");
    fs::write(&sz_path, &sz_bytes).unwrap();
    let sz_full = archive_listing::inspect_archive(&sz_path, "data.7z", sz_bytes.len() as u64, &[]).unwrap();
    assert_eq!(sz_full.kind, ArchiveKind::SevenZip);
    assert_eq!(sz_full.entries.len(), 2);
    assert_eq!(sz_full.entries[0].name, "readme.md");
    assert!(sz_full.entries[1].is_directory);
    let sz_partial =
        archive_listing::inspect_archive(&sz_path, "data.7z", sz_bytes.len() as u64, &[(32, sz_bytes.len() as u64)])
            .unwrap();
    assert!(sz_partial.partial);
    assert!(sz_partial.entries.is_empty());

    // ISO 9660 listing & recovery
    let iso_bytes = build_sample_iso_bytes();
    let iso_path = temp.path().join("disc.iso");
    fs::write(&iso_path, &iso_bytes).unwrap();
    let iso = archive_listing::inspect_archive(&iso_path, "disc.iso", iso_bytes.len() as u64, &[]).unwrap();
    assert_eq!(iso.kind, ArchiveKind::Iso);
    assert_eq!(iso.entries.len(), 1);
    assert_eq!(iso.entries[0].name, "INSTALL.TXT");
    assert_eq!(iso.entries[0].size, 24);
    let iso_rec =
        archive_recovery::recover_archive(&iso_path, &out_dir, "disc.iso", iso_bytes.len() as u64, &[]).unwrap();
    assert_eq!(iso_rec.file_name, "disc-rec.iso");
    assert_eq!(iso_rec.bytes_written, iso_bytes.len() as u64);
}

#[tokio::test]
async fn should_have_the_missing_list_of_an_archive_downloaded_first_unless_a_guest_asks() {
    for (caller, sought) in [(Caller::Admin, vec!["seek:0-511".to_owned()]), (Caller::Guest, vec![])] {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("001.part");
        fs::write(&path, vec![0; 5000]).unwrap();
        let fake = FakeEngine::new(dir.path());
        fake.with(|fake| {
            let mut download = api_samples::download();
            download.parts.missing = vec![(0, 5000)];
            fake.downloads = vec![download];
            fake.preview_target =
                Some(PreviewTarget { path, name: "talk.zip".to_owned(), size: 5000, complete: false });
        });
        let (_stop, closing) = watch::channel(false);
        let app = remote_api::router(fake.clone(), None, closing, None, None);
        let hash = data_encoding::HEXUPPER.encode(&api_samples::download().hash);
        let mut request = Request::builder().uri(format!("/downloads/{hash}/archive")).body(Body::empty()).unwrap();
        request.extensions_mut().insert(caller);

        let answer = app.oneshot(request).await.unwrap();

        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(fake.with(|fake| fake.calls.clone()), sought, "{caller:?}");
    }
}

#[tokio::test]
async fn should_expose_archive_listing_and_recovery_over_rest_api() {
    let temp = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(temp.path()).unwrap();
    dirs.create_all().unwrap();
    fs::create_dir_all(&dirs.downloads).unwrap();
    fs::create_dir_all(&dirs.temp).unwrap();

    let prefs = Preferences { ed2k_enabled: false, kad_enabled: false, ..Preferences::default() };
    preferences_codec::save(&dirs.config.join(preferences_codec::FILE_NAME), &prefs).unwrap();

    let engine = Engine::start_with(dirs.clone(), Switches::of(&[])).await.unwrap();
    let hash = [0x42u8; 16];
    let zip_sample = temp.path().join("source.zip");
    let zip_bytes = build_sample_zip(&zip_sample);
    let link = FileLink::of("release.zip", zip_bytes.len() as u64, hash).unwrap();
    engine.add_download(link, Some(true)).await.unwrap();

    // Populate the `.part` file on disk with the ZIP bytes so the download's archive can be inspected.
    let part_file = fs::read_dir(&dirs.temp)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().and_then(|s| s.to_str()) == Some("part"))
        .expect("part file created");
    fs::write(&part_file, &zip_bytes).unwrap();

    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(engine.clone(), None, closing, None, None);
    let hex_hash = data_encoding::HEXUPPER.encode(&hash);

    // Guest can inspect archive listing (read-only).
    let mut guest_list = Request::builder()
        .method(Method::GET)
        .uri(format!("/downloads/{hex_hash}/archive"))
        .body(Body::empty())
        .unwrap();
    guest_list.extensions_mut().insert(Caller::Guest);
    let list_res = app.clone().oneshot(guest_list).await.unwrap();
    assert_eq!(list_res.status(), StatusCode::OK);
    let listed: Value =
        serde_json::from_slice(&axum::body::to_bytes(list_res.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(listed["kind"], "zip");
    assert_eq!(listed["partial"], true);

    // Guest is forbidden from triggering recovery.
    let mut guest_rec = Request::builder()
        .method(Method::POST)
        .uri(format!("/downloads/{hex_hash}/archive/recover"))
        .body(Body::empty())
        .unwrap();
    guest_rec.extensions_mut().insert(Caller::Guest);
    assert_eq!(app.clone().oneshot(guest_rec).await.unwrap().status(), StatusCode::FORBIDDEN);

    // Admin request for an unknown download returns 404.
    let mut missing_req = Request::builder()
        .method(Method::GET)
        .uri("/downloads/00000000000000000000000000000000/archive")
        .body(Body::empty())
        .unwrap();
    missing_req.extensions_mut().insert(Caller::Admin);
    assert_eq!(app.clone().oneshot(missing_req).await.unwrap().status(), StatusCode::NOT_FOUND);

    // Admin recovery request exercises the recover handler (and returns 400 when all ranges are missing
    // in the fresh `.part.met`, or 200 when present).
    let mut admin_rec = Request::builder()
        .method(Method::POST)
        .uri(format!("/downloads/{hex_hash}/archive/recover"))
        .body(Body::empty())
        .unwrap();
    admin_rec.extensions_mut().insert(Caller::Admin);
    let rec_res = app.oneshot(admin_rec).await.unwrap();
    assert!(matches!(rec_res.status(), StatusCode::OK | StatusCode::BAD_REQUEST));

    engine.stop().await;
}

#[test]
fn should_handle_edge_cases_in_archive_listing_and_recovery_and_api_json() {
    use njmule_engine::files::archive_listing::{ArchiveEntry, ArchiveListing, GapMap};
    use njmule_engine::remote::api_json;

    let temp = TempDir::new().unwrap();
    let out_dir = temp.path().join("edge_out");
    fs::create_dir_all(&out_dir).unwrap();

    // GapMap overlapping/unsorted normalization and helpers.
    let gaps = GapMap::new(1000, &[(100, 300), (250, 400), (900, 1200), (50, 50)]);
    assert!(!gaps.is_complete());
    assert!(gaps.is_present(0, 100));
    assert!(!gaps.is_present(90, 20));
    assert_eq!(gaps.contiguous_from(0), 100);
    assert_eq!(gaps.contiguous_from(150), 0);
    assert_eq!(gaps.contiguous_from(400), 500);
    assert_eq!(gaps.present_ranges(), vec![(0, 100), (400, 900)]);

    // Unknown file format and recovery refusal.
    let plain = temp.path().join("notes.txt");
    fs::write(&plain, b"not an archive at all").unwrap();
    let unk = archive_listing::inspect_archive(&plain, "notes.txt", 21, &[]).unwrap();
    assert_eq!(unk.kind, ArchiveKind::Unknown);
    assert!(unk.entries.is_empty());
    assert!(archive_recovery::recover_archive(&plain, &out_dir, "notes.txt", 21, &[]).is_err());

    // Extension fallback when leading bytes are missing for each archive kind.
    for (fname, expected) in [
        ("part.zip", ArchiveKind::Zip),
        ("part.rar", ArchiveKind::Rar),
        ("part.7z", ArchiveKind::SevenZip),
        ("part.tar", ArchiveKind::Tar),
        ("part.iso", ArchiveKind::Iso),
    ] {
        let p = temp.path().join(fname);
        fs::write(&p, vec![0u8; 64]).unwrap();
        let res = archive_listing::inspect_archive(&p, fname, 64, &[(0, 64)]).unwrap();
        assert_eq!(res.kind, expected);
        assert!(res.partial);
        assert!(res.entries.is_empty());
    }

    // 7z compressed header (0x17) and unrecognised header (0x99).
    for prop in [0x17u8, 0x99u8] {
        let mut sz = vec![0u8; 34];
        sz[0..6].copy_from_slice(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]);
        sz[20..28].copy_from_slice(&2u64.to_le_bytes());
        sz[32] = prop;
        let p = temp.path().join(format!("hdr_{prop}.7z"));
        fs::write(&p, &sz).unwrap();
        let res = archive_listing::inspect_archive(&p, "x.7z", sz.len() as u64, &[]).unwrap();
        assert_eq!(res.kind, ArchiveKind::SevenZip);
        assert!(res.note.is_some());
    }

    // RAR5 archive with encrypted headers (header_type == 4).
    let mut rar5_enc = b"Rar!\x1A\x07\x01\x00".to_vec();
    rar5_enc.extend_from_slice(&0u32.to_le_bytes());
    rar5_enc.push(2); // header_size = 2
    rar5_enc.extend_from_slice(&[4, 0]); // header_type = 4 (encryption), flags = 0
    let enc_path = temp.path().join("enc.rar");
    fs::write(&enc_path, &rar5_enc).unwrap();
    let enc_res = archive_listing::inspect_archive(&enc_path, "enc.rar", rar5_enc.len() as u64, &[]).unwrap();
    assert_eq!(enc_res.kind, ArchiveKind::Rar);
    assert!(enc_res.note.is_some());

    // ZIP local header scan with leading noise bytes so signature scanner runs.
    let zip_sample = temp.path().join("noisy.zip");
    let zip_bytes = build_sample_zip(&zip_sample);
    let mut noisy = vec![0x00u8; 64];
    noisy.extend_from_slice(&zip_bytes);
    fs::write(&zip_sample, &noisy).unwrap();
    let noisy_res = archive_listing::inspect_archive(
        &zip_sample,
        "noisy.zip",
        noisy.len() as u64,
        &[(noisy.len() as u64 - 128, noisy.len() as u64)],
    )
    .unwrap();
    assert_eq!(noisy_res.kind, ArchiveKind::Zip);
    assert!(!noisy_res.entries.is_empty());

    // Verify api_json serializers for both ArchiveListing and RecoveryReport.
    let sample_listing = ArchiveListing {
        kind: ArchiveKind::Zip,
        entries: vec![ArchiveEntry {
            name: "a.txt".to_owned(),
            size: 12,
            packed_size: Some(10),
            is_directory: false,
            encrypted: true,
            crc: Some(0x1234ABCD),
            offset: Some(0),
            complete: true,
        }],
        partial: false,
        truncated: false,
        note: None,
        needs: vec![(100, 612)],
        headers_encrypted: true,
    };
    let json_listing = api_json::archive_listing(&sample_listing);
    assert_eq!(json_listing["entries"][0]["crc"], "1234ABCD");
    assert_eq!(json_listing["needs"], serde_json::json!([{ "start": 100, "end": 612 }]));
    assert_eq!(json_listing["headersEncrypted"], true);

    let rec =
        archive_recovery::recover_archive(&temp.path().join("bundle_json.zip"), &out_dir, "bundle_json.zip", 0, &[]);
    assert!(rec.is_err());
    let ok_zip = temp.path().join("ok_json.zip");
    let ok_bytes = build_sample_zip(&ok_zip);
    let ok_rec =
        archive_recovery::recover_archive(&ok_zip, &out_dir, "ok_json.zip", ok_bytes.len() as u64, &[]).unwrap();
    let json_rec = api_json::archive_recovery(&ok_rec);
    assert_eq!(json_rec["kind"], "zip");
    assert_eq!(json_rec["recoveredEntries"], 2);
}
