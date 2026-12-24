use super::*;
use sagui_sw::tiny_skia::Pixmap;
use std::path::Path;

impl TestHarness {
    pub fn pixmap(&self) -> &Pixmap {
        self.pixels
            .as_ref()
            .expect("enable pixels() or software(renderer) before mounting")
            .pixmap()
    }
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), String> {
        self.pixmap().save_png(path).map_err(|e| e.to_string())
    }
    /// Compare against a baseline. Only an explicit update writes expectations.
    #[track_caller]
    pub fn assert_snapshot(&self, path: impl AsRef<Path>) {
        self.assert_snapshot_with_tolerance(path, 0);
    }
    #[track_caller]
    pub fn assert_snapshot_with_tolerance(&self, path: impl AsRef<Path>, tolerance: u8) {
        let path = path.as_ref().with_extension("png");
        let actual = self.pixmap();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        if std::env::var("SAGUI_UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
            self.save_png(&path).unwrap();
            return;
        }
        let expected = Pixmap::load_png(&path);
        let actual_path = path.with_extension("actual.png");
        let diff_path = path.with_extension("diff.png");
        let expected=expected.unwrap_or_else(|error|{
            self.save_png(&actual_path).unwrap();
            panic!("cannot load {path:?}: {error}. Inspect {actual_path:?} before setting SAGUI_UPDATE_SNAPSHOTS=1");
        });
        if expected.width() != actual.width() || expected.height() != actual.height() {
            self.save_png(&actual_path).unwrap();
            panic!(
                "snapshot dimensions differ: expected {}×{}, got {}×{} ({actual_path:?})",
                expected.width(),
                expected.height(),
                actual.width(),
                actual.height()
            );
        }
        let count = SmokeSnapshot::diff_rgba(expected.data(), actual.data(), tolerance);
        if count == 0 {
            return;
        }
        self.save_png(&actual_path).unwrap();
        let mut diff = Pixmap::new(actual.width(), actual.height()).unwrap();
        for ((d, a), b) in diff
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(actual.data().as_chunks::<4>().0)
            .zip(expected.data().as_chunks::<4>().0)
        {
            if (0..4).any(|i| a[i].abs_diff(b[i]) > tolerance) {
                d.copy_from_slice(&[240, 32, 64, 255]);
            }
        }
        diff.save_png(&diff_path).unwrap();
        panic!("{count} differing pixels in {path:?}. See {actual_path:?} and {diff_path:?}");
    }
}
