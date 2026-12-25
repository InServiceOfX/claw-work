//! Profiles and jobs as a user writes them.

use claw_image::configuration::{Job, Profile, Sampler, read, requests};
use std::path::Path;

fn job(text: &str) -> Result<Job, String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("job.yml");
    std::fs::write(&path, text).unwrap();
    read(&path).map_err(|e| format!("{e:#}"))
}

const HEAD: &str = "output_directory: /tmp/x\nbase_filename: mug\n";

#[test]
fn a_batch_has_increasing_seeds_and_own_settings() {
    let job = job(&format!(
        "{HEAD}seed: 10\nnumber_of_images: 2\nprompts:\n  - a mug\n  - prompt: a hat\n    \
         seed: 5\n    width: 768\n    height: 1152\n    number_of_images: 1\n"
    ))
    .unwrap();
    let few = Sampler {
        steps: 8,
        guidance: 1.,
        terminal_level: None,
    };
    let images = job.images(&few).unwrap();
    let names: Vec<&str> = images.iter().map(|i| i.file.as_str()).collect();
    assert_eq!(names, ["mug-p01-s10", "mug-p01-s11", "mug-p02-s5"]);
    assert_eq!((images[2].width, images[2].height), (768, 1152));
    // Guidance 1 evaluates no negative prompt.
    let (prompts, list) = requests(&images);
    assert_eq!(prompts, ["a mug", "a hat"]);
    assert!(list.iter().all(|r| r.negative_prompt.is_none()));
    // With guidance the negative prompt is encoded once for the batch.
    let (prompts, list) = {
        let images = job.images(&Sampler::default()).unwrap();
        let (p, l) = requests(&images);
        (p.iter().map(|s| s.to_string()).collect::<Vec<_>>(), l)
    };
    assert_eq!(prompts, ["a mug", " ", "a hat"]);
    assert!(
        list.iter()
            .all(|r| r.negative_prompt == Some(1) && r.schedule.steps == 35)
    );
}

#[test]
fn mistakes_are_named() {
    let e = job(&format!("{HEAD}sede: 3\nprompts: [a]\n")).unwrap_err();
    assert!(e.contains("sede"), "{e}");
    let sampler = Sampler::default();
    let bad = |text: &str| {
        let e = job(&format!("{HEAD}{text}"))
            .unwrap()
            .images(&sampler)
            .unwrap_err();
        format!("{e:#}")
    };
    assert!(bad("width: 1000\nprompts: [a]\n").contains("1024 x 1024"));
    assert!(bad("prompts: []\n").contains("no prompts"));
    assert!(bad("guidance: 0.5\nprompts: [a]\n").contains("below 1"));
    assert!(bad("steps: 0\nprompts: [a]\n").contains("steps"));
}

#[test]
fn published_examples_parse() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Deployments/claw-image");
    let mut profiles = 0;
    for entry in std::fs::read_dir(root.join("profiles")).unwrap() {
        let path = entry.unwrap().path();
        if path.to_string_lossy().ends_with(".yml.example") {
            read::<Profile>(&path).unwrap();
            profiles += 1;
        }
    }
    assert!(profiles >= 2);
    let job: Job = read(&root.join("jobs/example.yml.example")).unwrap();
    assert!(!job.images(&Sampler::default()).unwrap().is_empty());
}
