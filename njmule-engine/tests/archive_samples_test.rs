// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Archives as real programs write them: 7z with its list packed or encrypted, ZIP written to a stream, gzipped TAR
//! with long names, and RAR 5 with a password.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::{DeflateEncoder, GzEncoder};
use njmule_engine::files::archive_listing::{self, ArchiveListing};
use njmule_engine::files::archive_recovery::{self, RecoveryReport};
use tempfile::TempDir;

const PACKED_7Z: &[u8] = include_bytes!("golden/archives/packed-header.7z");
const PLAIN_7Z: &[u8] = include_bytes!("golden/archives/plain-header.7z");
const ENCRYPTED_7Z: &[u8] = include_bytes!("golden/archives/encrypted-data.7z");
const HIDDEN_7Z: &[u8] = include_bytes!("golden/archives/encrypted-names.7z");

struct Archive {
    folder: TempDir,
    name: &'static str,
    data: Vec<u8>,
    missing: Vec<(u64, u64)>,
    listing: ArchiveListing,
    recovered: Option<RecoveryReport>,
}

fn given_an_archive(name: &'static str, data: &[u8]) -> Archive {
    given_an_archive_without(name, data, &[])
}

fn given_an_archive_without(name: &'static str, data: &[u8], missing: &[(usize, usize)]) -> Archive {
    let folder = TempDir::new().unwrap();
    let mut on_disk = data.to_vec();
    for &(start, end) in missing {
        on_disk[start..end].fill(0);
    }
    fs::write(folder.path().join(name), on_disk).unwrap();
    let missing = missing.iter().map(|&(start, end)| (start as u64, end as u64)).collect();
    Archive { folder, name, data: data.to_vec(), missing, listing: ArchiveListing::default(), recovered: None }
}

fn when_it_is_listed(archive: &mut Archive) {
    let size = archive.data.len() as u64;
    archive.listing =
        archive_listing::inspect_archive(&path_of(archive), archive.name, size, &archive.missing).unwrap();
}

fn when_it_is_recovered(archive: &mut Archive) {
    let size = archive.data.len() as u64;
    let to = archive.folder.path();
    let report = archive_recovery::recover_archive(&path_of(archive), to, archive.name, size, &archive.missing);
    archive.recovered = Some(report.unwrap());
}

fn path_of(archive: &Archive) -> PathBuf {
    archive.folder.path().join(archive.name)
}

// Each file with its size, a folder with none.
fn then_it_holds(archive: &Archive, files: &[(&str, Option<u64>)]) {
    let mut listed: Vec<(String, Option<u64>)> = archive
        .listing
        .entries
        .iter()
        .map(|entry| (entry.name.replace('\\', "/"), (!entry.is_directory).then_some(entry.size)))
        .collect();
    listed.sort();
    let files: Vec<(String, Option<u64>)> = files.iter().map(|(name, size)| ((*name).to_owned(), *size)).collect();
    assert_eq!(listed, files, "{:?}", archive.listing.note);
}

fn then_its_files_are(archive: &Archive, encrypted: bool, complete: bool) {
    for entry in archive.listing.entries.iter().filter(|entry| !entry.is_directory) {
        assert_eq!((entry.encrypted, entry.complete), (encrypted, complete), "{}", entry.name);
    }
}

fn then_it_hides_its_names(archive: &Archive) {
    assert!(archive.listing.headers_encrypted);
    assert!(archive.listing.entries.is_empty());
}

fn then_it_waits_for(archive: &Archive, start: usize, end: usize) {
    assert!(archive.listing.entries.is_empty());
    assert!(archive.listing.needs.contains(&(start as u64, end as u64)), "{:?}", archive.listing.needs);
}

fn then_the_copy_holds(archive: &Archive, files: &BTreeMap<String, Vec<u8>>, skipped: usize) {
    let report = archive.recovered.as_ref().unwrap();
    let copy = File::open(&report.output_path).unwrap();
    let found = if report.file_name.ends_with(".zip") { zip_files(copy) } else { tar_files(copy) };
    assert_eq!(&found, files);
    assert_eq!((report.recovered_entries, report.skipped_entries), (files.len(), skipped));
}

fn zip_files(copy: File) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(copy).unwrap();
    (0..zip.len())
        .map(|index| {
            let mut file = zip.by_index(index).unwrap();
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            (file.name().unwrap().into_owned(), content)
        })
        .collect()
}

fn tar_files(copy: File) -> BTreeMap<String, Vec<u8>> {
    tar::Archive::new(copy)
        .entries()
        .unwrap()
        .map(|file| {
            let mut file = file.unwrap();
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            (file.path().unwrap().to_string_lossy().into_owned(), content)
        })
        .collect()
}

fn files(named: &[(&str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
    named.iter().map(|(name, content)| ((*name).to_owned(), content.to_vec())).collect()
}

const SEVEN_FILES: [(&str, Option<u64>); 5] = [
    ("docs", None),
    ("docs/notes à.txt", Some(120)),
    ("docs/readme.txt", Some(1800)),
    ("empty", None),
    ("film.bin", Some(5000)),
];

// Bytes that do not compress.
fn noise(length: usize, seed: u32) -> Vec<u8> {
    let mut state = seed;
    (0..length)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        })
        .collect()
}

// A ZIP whose writer could not go back: sizes and checksum follow the data of each file.
fn streamed_zip(named: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, content) in named {
        let start = out.len() as u32;
        let mut packed = DeflateEncoder::new(Vec::new(), Compression::default());
        packed.write_all(content).unwrap();
        let packed = packed.finish().unwrap();
        let mut crc = flate2::Crc::new();
        crc.update(content);
        let sizes = [crc.sum(), packed.len() as u32, content.len() as u32].map(u32::to_le_bytes).concat();
        // The version needed, the flag, deflate, the time and the date.
        let common = [20u16, 8, 8, 0, 0x21].map(u16::to_le_bytes).concat();
        let lengths = [name.len() as u16, 0].map(u16::to_le_bytes).concat();
        out.extend([&b"PK\x03\x04"[..], &common, &[0; 12], &lengths, name.as_bytes(), &packed].concat());
        out.extend([&b"PK\x07\x08"[..], &sizes].concat());
        directory.extend([&b"PK\x01\x02"[..], &20u16.to_le_bytes(), &common, &sizes, &lengths, &[0; 10]].concat());
        directory.extend([&start.to_le_bytes()[..], name.as_bytes()].concat());
    }
    let (count, start) = (named.len() as u16, out.len() as u32);
    out.extend_from_slice(&directory);
    out.extend([&b"PK\x05\x06"[..], &[0; 4], &count.to_le_bytes(), &count.to_le_bytes()].concat());
    out.extend([&(directory.len() as u32).to_le_bytes()[..], &start.to_le_bytes(), &[0; 2]].concat());
    out
}

fn tar_of(named: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (name, content) in named {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        builder.append_data(&mut header, name, *content).unwrap();
    }
    builder.into_inner().unwrap()
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    packed.write_all(data).unwrap();
    packed.finish().unwrap()
}

// A RAR 5 archive of one file, with the record of its encryption when it has a password.
fn rar5(password: bool) -> Vec<u8> {
    // The size of the record, its type 1, then the version, flags, count, salt, initialisation vector.
    let extra = if password { [&[36, 1, 0, 0, 15][..], &[7; 32]].concat() } else { vec![3, 2, 0, 0] };
    let mut file = vec![2, 3, extra.len() as u8, 4, 0, 4, 0];
    file.extend([&[0, 0, 9][..], b"movie.mkv", &extra].concat());
    let mut out = b"Rar!\x1A\x07\x01\x00".to_vec();
    for header in [vec![1, 0, 0], file] {
        out.extend([&[0; 4][..], &[header.len() as u8], &header].concat());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&[0, 0, 0, 0, 3, 5, 0, 0]);
    out
}

#[test]
fn should_list_the_files_of_a_7z_whose_list_is_packed_or_not() {
    for (name, data) in [("packed.7z", PACKED_7Z), ("plain.7z", PLAIN_7Z)] {
        let mut archive = given_an_archive(name, data);

        when_it_is_listed(&mut archive);

        then_it_holds(&archive, &SEVEN_FILES);
        then_its_files_are(&archive, false, true);
    }
}

#[test]
fn should_list_the_files_of_a_7z_whose_data_has_yet_to_come() {
    let mut archive = given_an_archive_without("cut.7z", PACKED_7Z, &[(40, 200)]);

    when_it_is_listed(&mut archive);

    then_it_holds(&archive, &SEVEN_FILES);
    then_its_files_are(&archive, false, false);
}

#[test]
fn should_wait_for_the_packed_list_of_a_7z() {
    // The list is just before what tells where it is.
    let header = 32 + usize::try_from(u64::from_le_bytes(PACKED_7Z[12..20].try_into().unwrap())).unwrap();
    let mut archive = given_an_archive_without("cut.7z", PACKED_7Z, &[(header - 20, header)]);

    when_it_is_listed(&mut archive);

    then_it_waits_for(&archive, header - 20, header);
}

#[test]
fn should_tell_the_files_of_a_7z_that_need_a_password() {
    let mut archive = given_an_archive("secret.7z", ENCRYPTED_7Z);

    when_it_is_listed(&mut archive);

    then_it_holds(&archive, &SEVEN_FILES);
    then_its_files_are(&archive, true, true);
}

#[test]
fn should_tell_a_7z_that_hides_its_names() {
    let mut archive = given_an_archive("hidden.7z", HIDDEN_7Z);

    when_it_is_listed(&mut archive);

    then_it_hides_its_names(&archive);
}

#[test]
fn should_list_no_file_of_a_damaged_7z() {
    for at in [14, 30, PACKED_7Z.len() - 3] {
        let mut data = PACKED_7Z.to_vec();
        data[at] ^= 0xFF;
        let mut archive = given_an_archive("bad.7z", &data);

        when_it_is_listed(&mut archive);

        then_it_holds(&archive, &[]);
        assert!(!archive.listing.headers_encrypted, "byte {at}");
    }
}

#[test]
fn should_tell_the_files_of_a_rar5_that_need_a_password() {
    for password in [true, false] {
        let mut archive = given_an_archive("movie.rar", &rar5(password));

        when_it_is_listed(&mut archive);

        then_it_holds(&archive, &[("movie.mkv", Some(4))]);
        then_its_files_are(&archive, password, true);
    }
}

#[test]
fn should_recover_the_files_of_a_zip_written_to_a_stream() {
    let (film, text) = (noise(3000, 7), b"read me ".repeat(50));
    let zip = streamed_zip(&[("film.bin", &film), ("read.txt", &text)]);
    let directory = zip.windows(4).position(|bytes| bytes == b"PK\x01\x02").unwrap();
    for missing in [vec![], vec![(directory, zip.len())]] {
        let mut archive = given_an_archive_without("streamed.zip", &zip, &missing);

        when_it_is_recovered(&mut archive);

        then_the_copy_holds(&archive, &files(&[("film.bin", &film), ("read.txt", &text)]), 0);
    }
}

#[test]
fn should_leave_out_the_file_of_a_streamed_zip_that_has_a_gap() {
    let (film, text) = (noise(3000, 7), b"read me ".repeat(50));
    let zip = streamed_zip(&[("film.bin", &film), ("read.txt", &text)]);
    let mut archive = given_an_archive_without("streamed.zip", &zip, &[(1000, 1100)]);

    when_it_is_recovered(&mut archive);

    then_the_copy_holds(&archive, &files(&[("read.txt", &text)]), 1);
}

#[test]
fn should_recover_the_files_of_a_gzipped_tar_up_to_its_first_gap() {
    let long = format!("{}/second.bin", "folder".repeat(25));
    let (first, second, third) = (noise(200_000, 1), noise(1000, 2), noise(400_000, 3));
    let data = gzip(&tar_of(&[("first.bin", &first), (&long, &second), ("third.bin", &third)]));
    let mut archive = given_an_archive_without("pack.tar.gz", &data, &[(data.len() - 50_000, data.len() - 40_000)]);

    when_it_is_recovered(&mut archive);

    then_the_copy_holds(&archive, &files(&[("first.bin", &first), (&long, &second)]), 1);
}

#[test]
fn should_not_give_the_long_name_of_a_file_with_a_gap_to_the_next() {
    let long = format!("{}/first.bin", "folder".repeat(25));
    let (first, second) = (noise(5000, 1), noise(1000, 2));
    let data = tar_of(&[(&long, &first), ("second.bin", &second)]);
    let mut archive = given_an_archive_without("pack.tar", &data, &[(4000, 4100)]);

    when_it_is_recovered(&mut archive);

    then_the_copy_holds(&archive, &files(&[("second.bin", &second)]), 1);
}

#[test]
fn should_make_the_streamed_zip_of_the_tests_as_others_read_it() {
    let text = b"read me ".repeat(50);
    let zip = streamed_zip(&[("read.txt", &text)]);

    let mut read = Vec::new();
    DeflateDecoder::new(&zip[38..]).read_to_end(&mut read).unwrap();

    assert_eq!(read, text);
}
