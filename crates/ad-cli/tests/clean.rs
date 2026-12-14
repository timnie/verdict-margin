use std::{fs, io::Write, process::Command};
use zip::{write::SimpleFileOptions, ZipWriter};

#[test]
fn clean_file_and_summary_use_pending_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original.docx");
    let revised = dir.path().join("revised.txt");
    let clean = dir.path().join("clean.docx");
    let mut doc = ZipWriter::new(fs::File::create(&original).unwrap());
    doc.start_file("word/document.xml", SimpleFileOptions::default())
        .unwrap();
    doc.write_all(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
<w:p><w:r><w:t>剂量为5 mg。</w:t></w:r></w:p>
<w:p><w:r><w:t>本章考察居民阅读习惯。</w:t></w:r></w:p>
<w:p><w:r><w:t>The  result holds.</w:t></w:r></w:p>
</w:body></w:document>"#.as_bytes()).unwrap();
    doc.finish().unwrap();
    fs::write(
        &revised,
        "剂量为5 g。\n\n本章系统考察居民阅读习惯。\n\nThe result holds.",
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_ad-cli"))
        .arg(original)
        .arg(revised)
        .args(["--json", "--export-clean"])
        .arg(&clean)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let expected = "剂量为5 mg。\n\n本章考察居民阅读习惯。\n\nThe result holds.";
    let summary: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(summary["merged_chars"], expected.chars().count());
    assert_eq!(
        ad_core::extract_docx_text(&fs::read(clean).unwrap()).unwrap(),
        expected
    );
}
