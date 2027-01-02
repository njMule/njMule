// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for pure-Rust media metadata extraction (MP4, MKV/WebM, AVI, FLAC, WAV, MP3, Ogg),
//! strict 2 MiB read budget, container sniffer gating, caching, and REST API endpoints.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::fs;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::media_info::{self, MediaCache};
use njmule_engine::persist::preferences_codec;
use njmule_engine::protocol::ed2k::file_entry::FileEntry;
use njmule_engine::remote::remote_api::{self, Caller};
use njmule_engine::server::server_list::Address;
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::watch;
use tower::ServiceExt;

use crate::flow_lab::{self, FakeServer, Recorder, ServerConfig};
use crate::free_port;

fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

fn build_sample_mp4() -> Vec<u8> {
    let ftyp = mp4_box(b"ftyp", b"isom\x00\x00\x02\x00isommp41");

    // mvhd v0: timescale = 1000, duration = 125_000 (125s)
    let mut mvhd_body = vec![0u8; 24];
    mvhd_body[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd_body[16..20].copy_from_slice(&125_000u32.to_be_bytes());
    let mvhd = mp4_box(b"mvhd", &mvhd_body);

    // Video stsd with avc1 1920x1080
    let mut avc1 = vec![0u8; 40];
    avc1[0..4].copy_from_slice(&40u32.to_be_bytes());
    avc1[4..8].copy_from_slice(b"avc1");
    avc1[32..34].copy_from_slice(&1920u16.to_be_bytes());
    avc1[34..36].copy_from_slice(&1080u16.to_be_bytes());
    let mut stsd_v = vec![0u8; 8];
    stsd_v[7] = 1;
    stsd_v.extend_from_slice(&avc1);
    let trak_v = mp4_box(b"trak", &mp4_box(b"mdia", &mp4_box(b"minf", &mp4_box(b"stbl", &mp4_box(b"stsd", &stsd_v)))));

    // Audio stsd with mp4a 2ch 48000Hz
    let mut mp4a = vec![0u8; 40];
    mp4a[0..4].copy_from_slice(&40u32.to_be_bytes());
    mp4a[4..8].copy_from_slice(b"mp4a");
    mp4a[24..26].copy_from_slice(&2u16.to_be_bytes());
    mp4a[32..36].copy_from_slice(&(48_000u32 << 16).to_be_bytes());
    let mut stsd_a = vec![0u8; 8];
    stsd_a[7] = 1;
    stsd_a.extend_from_slice(&mp4a);
    let trak_a = mp4_box(b"trak", &mp4_box(b"mdia", &mp4_box(b"minf", &mp4_box(b"stbl", &mp4_box(b"stsd", &stsd_a)))));

    // udta -> meta -> ilst -> ©nam, ©ART, ©alb
    let ilst_item = |tag: &[u8; 4], text: &str| {
        let mut data = vec![0u8; 8];
        data.extend_from_slice(text.as_bytes());
        mp4_box(tag, &mp4_box(b"data", &data))
    };
    let mut ilst_payload = Vec::new();
    ilst_payload.extend_from_slice(&ilst_item(b"\xA9nam", "Big Buck Bunny"));
    ilst_payload.extend_from_slice(&ilst_item(b"\xA9ART", "Blender Foundation"));
    ilst_payload.extend_from_slice(&ilst_item(b"\xA9alb", "Open Movies"));
    let mut meta_body = vec![0u8; 4]; // fullbox flags
    meta_body.extend_from_slice(&mp4_box(b"ilst", &ilst_payload));
    let udta = mp4_box(b"udta", &mp4_box(b"meta", &meta_body));

    let mut moov_body = Vec::new();
    moov_body.extend_from_slice(&mvhd);
    moov_body.extend_from_slice(&trak_v);
    moov_body.extend_from_slice(&trak_a);
    moov_body.extend_from_slice(&udta);
    let moov = mp4_box(b"moov", &moov_body);

    let mdat = mp4_box(b"mdat", &[0u8; 64]);
    [ftyp, mdat, moov].concat()
}

fn ebml_vint_size(val: usize) -> Vec<u8> {
    match val {
        0..127 => vec![0x80 | (val as u8)],
        127..0x3FFF => vec![0x40 | ((val >> 8) as u8), (val & 0xFF) as u8],
        _ => (0x1000_0000 | val as u32).to_be_bytes().to_vec(),
    }
}

fn ebml_elem(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(id);
    out.extend_from_slice(&ebml_vint_size(payload.len()));
    out.extend_from_slice(payload);
    out
}

fn build_sample_mkv() -> Vec<u8> {
    let ebml_hdr = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &ebml_elem(&[0x42, 0x82], b"matroska"));
    let mut info_body = Vec::new();
    info_body.extend_from_slice(&ebml_elem(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()[1..]));
    info_body.extend_from_slice(&ebml_elem(&[0x44, 0x89], &90_000.0f64.to_be_bytes())); // 90s
    info_body.extend_from_slice(&ebml_elem(&[0x7B, 0xA9], b"Matroska Demo"));
    let info = ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &info_body);

    let mut vid_body = Vec::new();
    vid_body.extend_from_slice(&ebml_elem(&[0xB0], &1280u16.to_be_bytes()));
    vid_body.extend_from_slice(&ebml_elem(&[0xBA], &720u16.to_be_bytes()));
    let mut track_v = Vec::new();
    track_v.extend_from_slice(&ebml_elem(&[0x83], &[1]));
    track_v.extend_from_slice(&ebml_elem(&[0x86], b"V_MPEGH/ISO/HEVC"));
    track_v.extend_from_slice(&ebml_elem(&[0xE0], &vid_body));

    let mut aud_body = Vec::new();
    aud_body.extend_from_slice(&ebml_elem(&[0xB5], &48_000.0f32.to_be_bytes()));
    aud_body.extend_from_slice(&ebml_elem(&[0x9F], &[6]));
    let mut track_a = Vec::new();
    track_a.extend_from_slice(&ebml_elem(&[0x83], &[2]));
    track_a.extend_from_slice(&ebml_elem(&[0x86], b"A_OPUS"));
    track_a.extend_from_slice(&ebml_elem(&[0xE1], &aud_body));

    let mut tracks_body = Vec::new();
    tracks_body.extend_from_slice(&ebml_elem(&[0xAE], &track_v));
    tracks_body.extend_from_slice(&ebml_elem(&[0xAE], &track_a));
    let tracks = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &tracks_body);

    let seg = ebml_elem(&[0x18, 0x53, 0x80, 0x67], &[info, tracks].concat());
    [ebml_hdr, seg].concat()
}

fn riff_chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + body.len() + 1);
    out.extend_from_slice(tag);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn build_sample_avi() -> Vec<u8> {
    let mut avih = vec![0u8; 56];
    avih[0..4].copy_from_slice(&40_000u32.to_le_bytes()); // 25 fps
    avih[16..20].copy_from_slice(&2500u32.to_le_bytes()); // 100s
    avih[32..36].copy_from_slice(&640u32.to_le_bytes());
    avih[36..40].copy_from_slice(&480u32.to_le_bytes());

    let mut strh_v = vec![0u8; 16];
    strh_v[0..4].copy_from_slice(b"vids");
    strh_v[4..8].copy_from_slice(b"XVID");
    let mut strf_v = vec![0u8; 40];
    strf_v[16..20].copy_from_slice(b"XVID");
    let mut strl_v = b"strl".to_vec();
    strl_v.extend_from_slice(&riff_chunk(b"strh", &strh_v));
    strl_v.extend_from_slice(&riff_chunk(b"strf", &strf_v));

    let mut strh_a = vec![0u8; 16];
    strh_a[0..4].copy_from_slice(b"auds");
    let mut strf_a = vec![0u8; 16];
    strf_a[0..2].copy_from_slice(&0x0055u16.to_le_bytes()); // MP3
    strf_a[2..4].copy_from_slice(&2u16.to_le_bytes());
    strf_a[4..8].copy_from_slice(&44_100u32.to_le_bytes());
    let mut strl_a = b"strl".to_vec();
    strl_a.extend_from_slice(&riff_chunk(b"strh", &strh_a));
    strl_a.extend_from_slice(&riff_chunk(b"strf", &strf_a));

    let mut hdrl = b"hdrl".to_vec();
    hdrl.extend_from_slice(&riff_chunk(b"avih", &avih));
    hdrl.extend_from_slice(&riff_chunk(b"LIST", &strl_v));
    hdrl.extend_from_slice(&riff_chunk(b"LIST", &strl_a));

    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&riff_chunk(b"LIST", &hdrl));
    riff_chunk(b"RIFF", &body)
}

fn build_sample_flac() -> Vec<u8> {
    let mut out = b"fLaC".to_vec();
    // STREAMINFO (type 0, 34 bytes): 44100 Hz, 2 channels, 16 bps, 44100 * 60 samples (60s)
    let mut si = vec![0u8; 34];
    let packed: u64 = (44_100u64 << 44) | (1u64 << 41) | (15u64 << 36) | (44_100u64 * 60);
    si[10..18].copy_from_slice(&packed.to_be_bytes());
    out.extend_from_slice(&[0x00, 0, 0, 34]);
    out.extend_from_slice(&si);

    // VORBIS_COMMENT (type 4, last = 0x84)
    let mut vc = Vec::new();
    let vendor = b"njmule";
    vc.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    vc.extend_from_slice(vendor);
    vc.extend_from_slice(&2u32.to_le_bytes());
    for tag in [b"TITLE=Night Jazz".as_slice(), b"ARTIST=Miles"] {
        vc.extend_from_slice(&(tag.len() as u32).to_le_bytes());
        vc.extend_from_slice(tag);
    }
    out.extend_from_slice(&[0x84, 0, 0, vc.len() as u8]);
    out.extend_from_slice(&vc);
    out
}

fn build_sample_wav() -> Vec<u8> {
    let mut fmt = vec![0u8; 16];
    fmt[0..2].copy_from_slice(&1u16.to_le_bytes()); // PCM
    fmt[2..4].copy_from_slice(&2u16.to_le_bytes()); // stereo
    fmt[4..8].copy_from_slice(&44_100u32.to_le_bytes());
    fmt[8..12].copy_from_slice(&176_400u32.to_le_bytes()); // byte_rate
    let mut body = b"WAVE".to_vec();
    body.extend_from_slice(&riff_chunk(b"fmt ", &fmt));
    body.extend_from_slice(b"data");
    body.extend_from_slice(&(176_400u32 * 5).to_le_bytes()); // 5 seconds
    body.extend_from_slice(&[0u8; 32]);
    riff_chunk(b"RIFF", &body)
}

fn build_sample_mp3() -> Vec<u8> {
    // ID3v2.3 header with TIT2 + TPE1 + MPEG1 Layer 3 192 kbps 44100 Hz stereo frame
    let make_frame = |id: &[u8; 4], text: &str| {
        let mut f = Vec::new();
        f.extend_from_slice(id);
        f.extend_from_slice(&((1 + text.len()) as u32).to_be_bytes());
        f.extend_from_slice(&[0, 0, 3]); // flags + UTF-8
        f.extend_from_slice(text.as_bytes());
        f
    };
    let mut tag_body = Vec::new();
    tag_body.extend_from_slice(&make_frame(b"TIT2", "Synthwave"));
    tag_body.extend_from_slice(&make_frame(b"TPE1", "Retro Artist"));

    let mut out = Vec::new();
    out.extend_from_slice(b"ID3\x03\x00\x00");
    out.extend_from_slice(&[0, 0, 0, tag_body.len() as u8]);
    out.extend_from_slice(&tag_body);
    // MPEG1 Layer3 (0xFF 0xFB), bitrate idx 11 (192 kbps = 0xB0), rate idx 0 (44100 = 0x00), stereo (0x00)
    out.extend_from_slice(&[0xFF, 0xFB, 0xB0, 0x00]);
    // 24_000 bytes/sec * 10s = 240_000 bytes -> small pad so duration >= 1s
    out.extend_from_slice(&vec![0u8; 48_000]);
    out
}

fn build_sample_ogg_opus() -> Vec<u8> {
    let mut out = Vec::new();
    // First OggS page with OpusHead (2 ch) + OpusTags
    out.extend_from_slice(b"OggS\x00\x02");
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&[0u8; 13]);
    let mut head = b"OpusHead\x01\x02".to_vec();
    head.extend_from_slice(&[0u8; 9]);
    out.extend_from_slice(&head);
    let mut tags = b"OpusTags".to_vec();
    tags.extend_from_slice(&4u32.to_le_bytes());
    tags.extend_from_slice(b"test");
    tags.extend_from_slice(&1u32.to_le_bytes());
    let comment = b"ALBUM=Opus Live";
    tags.extend_from_slice(&(comment.len() as u32).to_le_bytes());
    tags.extend_from_slice(comment);
    out.extend_from_slice(&tags);
    // Final OggS page with granule = 48_000 * 30 (30 seconds)
    out.extend_from_slice(b"OggS\x00\x04");
    out.extend_from_slice(&(48_000u64 * 30).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out
}

#[test]
fn should_extract_media_info_for_all_supported_containers_and_skip_non_media() {
    let temp = TempDir::new().unwrap();
    let cache = MediaCache::new();

    // Non-media file is skipped immediately via ContainerSniffer.
    let txt_path = temp.path().join("notes.txt");
    fs::write(&txt_path, b"Plain text document that is not media.").unwrap();
    assert!(cache.inspect(&txt_path).unwrap().is_none());

    // MP4
    let mp4_path = temp.path().join("movie.mp4");
    fs::write(&mp4_path, build_sample_mp4()).unwrap();
    let mp4 = cache.inspect(&mp4_path).unwrap().expect("mp4 parsed");
    assert_eq!(mp4.container, "mp4");
    assert_eq!(mp4.duration_secs, Some(125));
    assert_eq!(mp4.video_codec.as_deref(), Some("H.264"));
    assert_eq!(mp4.audio_codec.as_deref(), Some("AAC"));
    assert_eq!(mp4.width, Some(1920));
    assert_eq!(mp4.height, Some(1080));
    assert_eq!(mp4.sample_rate, Some(48_000));
    assert_eq!(mp4.channels, Some(2));
    assert_eq!(mp4.title.as_deref(), Some("Big Buck Bunny"));
    assert_eq!(mp4.artist.as_deref(), Some("Blender Foundation"));
    assert_eq!(mp4.album.as_deref(), Some("Open Movies"));
    // Second call hits cache identically.
    assert_eq!(cache.inspect(&mp4_path).unwrap(), Some(mp4));

    // MKV
    let mkv_path = temp.path().join("clip.mkv");
    fs::write(&mkv_path, build_sample_mkv()).unwrap();
    let mkv = media_info::extract(&mkv_path).unwrap().expect("mkv parsed");
    assert_eq!(mkv.container, "mkv");
    assert_eq!(mkv.duration_secs, Some(90));
    assert_eq!(mkv.video_codec.as_deref(), Some("HEVC"));
    assert_eq!(mkv.audio_codec.as_deref(), Some("Opus"));
    assert_eq!(mkv.width, Some(1280));
    assert_eq!(mkv.height, Some(720));
    assert_eq!(mkv.sample_rate, Some(48_000));
    assert_eq!(mkv.channels, Some(6));
    assert_eq!(mkv.title.as_deref(), Some("Matroska Demo"));

    // AVI
    let avi_path = temp.path().join("retro.avi");
    fs::write(&avi_path, build_sample_avi()).unwrap();
    let avi = media_info::extract(&avi_path).unwrap().expect("avi parsed");
    assert_eq!(avi.container, "avi");
    assert_eq!(avi.duration_secs, Some(100));
    assert_eq!(avi.video_codec.as_deref(), Some("XVID"));
    assert_eq!(avi.audio_codec.as_deref(), Some("MP3"));
    assert_eq!(avi.width, Some(640));
    assert_eq!(avi.height, Some(480));

    // FLAC
    let flac_path = temp.path().join("jazz.flac");
    fs::write(&flac_path, build_sample_flac()).unwrap();
    let flac = media_info::extract(&flac_path).unwrap().expect("flac parsed");
    assert_eq!(flac.container, "flac");
    assert_eq!(flac.duration_secs, Some(60));
    assert_eq!(flac.sample_rate, Some(44_100));
    assert_eq!(flac.channels, Some(2));
    assert_eq!(flac.title.as_deref(), Some("Night Jazz"));
    assert_eq!(flac.artist.as_deref(), Some("Miles"));

    // WAV
    let wav_path = temp.path().join("sound.wav");
    fs::write(&wav_path, build_sample_wav()).unwrap();
    let wav = media_info::extract(&wav_path).unwrap().expect("wav parsed");
    assert_eq!(wav.container, "wav");
    assert_eq!(wav.duration_secs, Some(5));
    assert_eq!(wav.audio_codec.as_deref(), Some("PCM"));
    assert_eq!(wav.bitrate_kbps, Some(1411));

    // MP3
    let mp3_path = temp.path().join("track.mp3");
    fs::write(&mp3_path, build_sample_mp3()).unwrap();
    let mp3 = media_info::extract(&mp3_path).unwrap().expect("mp3 parsed");
    assert_eq!(mp3.container, "mp3");
    assert_eq!(mp3.bitrate_kbps, Some(192));
    assert_eq!(mp3.sample_rate, Some(44_100));
    assert_eq!(mp3.channels, Some(2));
    assert_eq!(mp3.title.as_deref(), Some("Synthwave"));
    assert_eq!(mp3.artist.as_deref(), Some("Retro Artist"));

    // OGG Opus
    let ogg_path = temp.path().join("voice.ogg");
    fs::write(&ogg_path, build_sample_ogg_opus()).unwrap();
    let ogg = media_info::extract(&ogg_path).unwrap().expect("ogg parsed");
    assert_eq!(ogg.container, "ogg");
    assert_eq!(ogg.audio_codec.as_deref(), Some("Opus"));
    assert_eq!(ogg.duration_secs, Some(30));
    assert_eq!(ogg.channels, Some(2));
    assert_eq!(ogg.album.as_deref(), Some("Opus Live"));
}

#[tokio::test]
async fn should_serve_media_info_for_downloads_over_rest_api() {
    let temp = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(temp.path()).unwrap();
    dirs.create_all().unwrap();
    fs::create_dir_all(&dirs.downloads).unwrap();
    fs::create_dir_all(&dirs.temp).unwrap();

    let prefs = Preferences { ed2k_enabled: false, kad_enabled: false, ..Preferences::default() };
    preferences_codec::save(&dirs.config.join(preferences_codec::FILE_NAME), &prefs).unwrap();

    let engine = Engine::start_with(dirs.clone(), Switches::of(&[])).await.unwrap();
    let hash = [0x77u8; 16];
    let mp4_bytes = build_sample_mp4();
    let link = FileLink::of("sample.mp4", mp4_bytes.len() as u64, hash).unwrap();
    engine.add_download(link, Some(true)).await.unwrap();

    let part_file = fs::read_dir(&dirs.temp)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().and_then(|s| s.to_str()) == Some("part"))
        .expect("part file created");
    fs::write(&part_file, &mp4_bytes).unwrap();

    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(engine.clone(), None, closing, None, None);
    let hex_hash = data_encoding::HEXUPPER.encode(&hash);

    // Guest can read download media info.
    let mut req = Request::builder()
        .method(Method::GET)
        .uri(format!("/downloads/{hex_hash}/media"))
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(Caller::Guest);
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(body["container"], "mp4");
    assert_eq!(body["videoCodec"], "H.264");
    assert_eq!(body["width"], 1920);
    assert_eq!(body["height"], 1080);

    // Unknown shared file returns 404.
    let mut unknown = Request::builder()
        .method(Method::GET)
        .uri("/shared/00000000000000000000000000000000/media")
        .body(Body::empty())
        .unwrap();
    unknown.extensions_mut().insert(Caller::Admin);
    assert_eq!(app.oneshot(unknown).await.unwrap().status(), StatusCode::NOT_FOUND);

    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_tell_the_server_the_media_details_of_a_shared_file_without_reading_it_again_later() {
    let Some(lan) = flow_lab::lan_address() else {
        return;
    };
    let profile = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(profile.path()).unwrap();
    dirs.create_all().unwrap();
    fs::create_dir_all(&dirs.downloads).unwrap();
    fs::write(dirs.downloads.join("night.flac"), build_sample_flac()).unwrap();
    let port = free_port::free_port();
    let preferences = format!("net.tcpPort={port}\nsecurity.filterLan=false\nnet.kad.enabled=false\n");
    fs::write(dirs.config.join("njmule.properties"), preferences).unwrap();
    for run in ["first", "second"] {
        let config = ServerConfig { client_id: flow_lab::high_id(lan), welcome: String::new(), results: Vec::new() };
        let server = FakeServer::start(lan, config, &mut Recorder::default()).await;
        let engine = Engine::start_with(dirs.clone(), Switches::QUIET).await.unwrap();

        engine.connect_server(Some(Address::new(u32::from(lan), server.port()))).await.unwrap();

        let length = |offer: &FileEntry| offer.media().length;
        let deadline = Instant::now() + Duration::from_secs(100);
        while !server.offers().iter().any(|offer| length(offer) == 60) {
            assert!(Instant::now() < deadline, "the {run} time: {:?}", server.offers());
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let lengths: Vec<u32> = server.offers().iter().map(length).collect();
        assert!(run == "first" || lengths == [60], "known from the first offer on: {lengths:?}");
        engine.stop().await;
    }
}

// A tag of a Matroska file: the level it speaks of, 50 for an album and 30 for a track, then names and values.
fn mkv_tag(level: Option<u8>, values: &[(&str, &str)]) -> Vec<u8> {
    let targets = level.map_or(Vec::new(), |level| ebml_elem(&[0x68, 0xCA], &[level]));
    let mut tag = ebml_elem(&[0x63, 0xC0], &targets);
    for (name, value) in values {
        let named = [ebml_elem(&[0x45, 0xA3], name.as_bytes()), ebml_elem(&[0x44, 0x87], value.as_bytes())].concat();
        tag.extend(ebml_elem(&[0x67, 0xC8], &named));
    }
    ebml_elem(&[0x73, 0x73], &tag)
}

fn mkv_with_tags(tags: &[Vec<u8>], after_the_media: bool) -> Vec<u8> {
    let tags = ebml_elem(&[0x12, 0x54, 0xC3, 0x67], &tags.concat());
    let scale = ebml_elem(&[0x2A, 0xD7, 0xB1], &[0x0F, 0x42, 0x40]);
    let info = ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &scale);
    let media = ebml_elem(&[0x1F, 0x43, 0xB6, 0x75], &vec![0x55; 900 * 1024]);
    let segment = if after_the_media {
        // The head, of a length that its position does not change, tells where the tags are.
        let head = |position: usize| {
            let id = ebml_elem(&[0x53, 0xAB], &[0x12, 0x54, 0xC3, 0x67]);
            let at = ebml_elem(&[0x53, 0xAC], &(position as u64).to_be_bytes());
            ebml_elem(&[0x11, 0x4D, 0x9B, 0x74], &ebml_elem(&[0x4D, 0xBB], &[id, at].concat()))
        };
        let position = head(0).len() + info.len() + media.len();
        [head(position), info, media, tags].concat()
    } else {
        [info, tags, media].concat()
    };
    let mut out = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &ebml_elem(&[0x42, 0x82], b"matroska"));
    out.extend([0x18, 0x53, 0x80, 0x67, 0x01]);
    out.extend_from_slice(&(segment.len() as u64).to_be_bytes()[1..]);
    out.extend(segment);
    out
}

fn then_the_tags_are(data: &[u8], title: Option<&str>, artist: Option<&str>, album: Option<&str>) {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("song.mka");
    fs::write(&path, data).unwrap();
    let info = media_info::extract(&path).unwrap().unwrap();
    assert_eq!((info.title.as_deref(), info.artist.as_deref(), info.album.as_deref()), (title, artist, album));
}

#[test]
fn should_read_the_tags_of_a_matroska_file_before_or_after_its_media() {
    let tags = [mkv_tag(None, &[("title", "The Song"), ("ARTIST", "The Band"), ("ALBUM", "The Record")])];
    for after_the_media in [false, true] {
        let data = mkv_with_tags(&tags, after_the_media);

        then_the_tags_are(&data, Some("The Song"), Some("The Band"), Some("The Record"));
    }
}

#[test]
fn should_take_the_title_of_an_album_apart_from_that_of_its_track() {
    let tags = [
        mkv_tag(Some(50), &[("TITLE", "The Record"), ("ARTIST", "The Band")]),
        mkv_tag(Some(30), &[("TITLE", "The Song")]),
    ];

    then_the_tags_are(&mkv_with_tags(&tags, false), Some("The Song"), Some("The Band"), Some("The Record"));
}

#[test]
fn should_read_no_tags_where_a_matroska_file_wrongly_says_they_are() {
    let mut data = mkv_with_tags(&[mkv_tag(None, &[("ARTIST", "The Band")])], true);
    data.truncate(data.len() - 60);

    then_the_tags_are(&data, None, None, None);
}
