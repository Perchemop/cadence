//! Integration tests for backup and recovery functionality.

use std::fs;
use tempfile::TempDir;

/// Create a sample project for testing.
fn sample_project() -> cadence_core::model::Project {
    let start = time::Date::from_calendar_date(2026, time::Month::January, 5).unwrap();
    let mut project = cadence_core::model::Project::new("Integration Test Project", start);

    // Add some activities
    let mut stack = cadence_commands::CommandStack::new();
    let a1 = project.next_activity_id();
    stack
        .execute(
            &mut project,
            Box::new(cadence_commands::CreateActivity::new(a1, "Activity 1", 5)),
        )
        .unwrap();
    let a2 = project.next_activity_id();
    stack
        .execute(
            &mut project,
            Box::new(cadence_commands::CreateActivity::new(a2, "Activity 2", 3)),
        )
        .unwrap();
    let a3 = project.next_activity_id();
    stack
        .execute(
            &mut project,
            Box::new(cadence_commands::CreateActivity::new(a3, "Activity 3", 4)),
        )
        .unwrap();

    // Add a relationship
    let rel = project.next_relationship_id();
    stack
        .execute(
            &mut project,
            Box::new(cadence_commands::CreateRelationship::new(
                rel,
                a1,
                a2,
                cadence_core::model::LinkType::Fs,
                0,
            )),
        )
        .unwrap();

    project
}

#[test]
fn backup_created_on_second_save() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("project.cadence");
    let project = sample_project();

    // First save - no backup should exist
    cadence_persistence::save_project(&project, &path).unwrap();
    assert!(!path.with_extension("bak").exists());

    // Modify and save again - backup should be created
    let mut modified = project.clone();
    modified.name = "Modified Project".to_string();
    cadence_persistence::save_project(&modified, &path).unwrap();

    // Verify backup exists and contains original data
    let backup_path = path.with_extension("bak");
    assert!(backup_path.exists());

    let loaded_backup = cadence_persistence::load_project(&backup_path).unwrap();
    assert_eq!(loaded_backup.name, "Integration Test Project");
    assert_eq!(loaded_backup.activities.len(), project.activities.len());

    // Current file should have modified name
    let loaded = cadence_persistence::load_project(&path).unwrap();
    assert_eq!(loaded.name, "Modified Project");
}

#[test]
fn backup_contains_valid_cadence_project() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("project.cadence");
    let project = sample_project();

    cadence_persistence::save_project(&project, &path).unwrap();
    let mut modified = project.clone();
    modified.name = "Modified".to_string();
    cadence_persistence::save_project(&modified, &path).unwrap();

    let backup_path = path.with_extension("bak");
    let loaded_backup = cadence_persistence::load_project(&backup_path).unwrap();

    // Verify all expected tables are present
    assert!(loaded_backup.activities.len() >= 3);
    assert!(!loaded_backup.relationships.is_empty());
    assert_eq!(loaded_backup.name, "Integration Test Project");
}

#[test]
fn recover_from_backup_restores_original() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("project.cadence");
    let project = sample_project();

    // Save original
    cadence_persistence::save_project(&project, &path).unwrap();

    // Modify and save again (creates backup)
    let mut modified = project.clone();
    modified.name = "Corrupted".to_string();
    modified.activities[0].name = "Damaged".to_string();
    cadence_persistence::save_project(&modified, &path).unwrap();

    // Verify current state is modified
    let loaded = cadence_persistence::load_project(&path).unwrap();
    assert_eq!(loaded.name, "Corrupted");
    assert_eq!(loaded.activities[0].name, "Damaged");

    // Load from backup and save to original path (simulating recover)
    let backup_path = path.with_extension("bak");
    let recovered = cadence_persistence::load_project(&backup_path).unwrap();
    cadence_persistence::save_project(&recovered, &path).unwrap();

    // Verify restored to original
    let restored = cadence_persistence::load_project(&path).unwrap();
    assert_eq!(restored.name, "Integration Test Project");
    assert_eq!(restored.activities[0].name, "Activity 1");
}

#[test]
fn recover_validates_backup_before_restore() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("project.cadence");
    let project = sample_project();

    cadence_persistence::save_project(&project, &path).unwrap();
    let mut modified = project.clone();
    modified.name = "Modified".to_string();
    cadence_persistence::save_project(&modified, &path).unwrap();

    // Corrupt the backup file
    let backup_path = path.with_extension("bak");
    fs::write(&backup_path, b"corrupted backup data").unwrap();

    // Attempting to load corrupted backup should fail
    let result = cadence_persistence::load_project(&backup_path);
    assert!(result.is_err());

    match result.unwrap_err() {
        cadence_persistence::PersistenceError::CorruptFile { .. } => {}
        other => panic!("expected CorruptFile error, got {other:?}"),
    }
}

#[test]
fn recover_missing_backup_returns_error() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("project.cadence");
    let project = sample_project();

    cadence_persistence::save_project(&project, &path).unwrap();

    // No backup exists yet (first save)
    let backup_path = path.with_extension("bak");
    assert!(!backup_path.exists());

    // Try to load non-existent backup
    let result = cadence_persistence::load_project(&backup_path);
    assert!(result.is_err());

    match result.unwrap_err() {
        cadence_persistence::PersistenceError::NotFound(_) => {}
        other => panic!("expected NotFound error, got {other:?}"),
    }
}

#[test]
fn multiple_saves_preserve_first_backup() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("project.cadence");
    let project = sample_project();

    // First save
    cadence_persistence::save_project(&project, &path).unwrap();
    assert!(!path.with_extension("bak").exists());

    // Second save - creates backup of original
    let mut v2 = project.clone();
    v2.name = "Version 2".to_string();
    cadence_persistence::save_project(&v2, &path).unwrap();

    let backup_after_v2 = path.with_extension("bak");
    assert!(backup_after_v2.exists());
    let backup_v1 = cadence_persistence::load_project(&backup_after_v2).unwrap();
    assert_eq!(backup_v1.name, "Integration Test Project");

    // Third save - should overwrite backup with version 2
    let mut v3 = project.clone();
    v3.name = "Version 3".to_string();
    cadence_persistence::save_project(&v3, &path).unwrap();

    let backup_after_v3 = path.with_extension("bak");
    assert!(backup_after_v3.exists());
    let backup_v2 = cadence_persistence::load_project(&backup_after_v3).unwrap();
    assert_eq!(backup_v2.name, "Version 2");
}

#[test]
fn recover_preserves_all_project_data() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("project.cadence");
    let project = sample_project();

    cadence_persistence::save_project(&project, &path).unwrap();

    // Modify multiple fields
    let mut corrupted = project.clone();
    corrupted.name = "Corrupted Project".to_string();
    corrupted.activities[0].name = "Bad Activity".to_string();
    corrupted.activities[0].original_duration = 99;
    corrupted.relationships.clear(); // Remove relationships
    cadence_persistence::save_project(&corrupted, &path).unwrap();

    // Recover from backup
    let backup_path = path.with_extension("bak");
    let recovered = cadence_persistence::load_project(&backup_path).unwrap();
    cadence_persistence::save_project(&recovered, &path).unwrap();

    // Verify everything restored
    let restored = cadence_persistence::load_project(&path).unwrap();
    assert_eq!(restored.name, project.name);
    assert_eq!(restored.activities.len(), project.activities.len());
    assert_eq!(restored.relationships.len(), project.relationships.len());
    assert_eq!(restored.activities[0].name, project.activities[0].name);
    assert_eq!(
        restored.activities[0].original_duration,
        project.activities[0].original_duration
    );
}
