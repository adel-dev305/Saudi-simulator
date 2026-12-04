export type ConsoleGen = 'PS1' | 'PS2' | 'PS3' | 'PS4';

export type GraphicsPreset = 'Performance1080p' | 'Balanced1440p' | 'Ultra4k';

export interface HardwareCapabilities {
  os_name: string;
  arch: string;
  logical_cores: number;
  avx2_supported: boolean;
  recommended_preset: GraphicsPreset;
  ps1_ready: boolean;
  ps2_ready: boolean;
  ps3_ready: boolean;
  ps4_ready: boolean;
  summary_ar: string;
}

export interface BiosStatusEntry {
  console: ConsoleGen;
  emulator: string;
  embedded_ready: boolean;
  mode_label_ar: string;
  target_directory: string;
  detected_files: string[];
  integrity_verified: boolean;
}

export interface EmulatorInstallStatus {
  console: ConsoleGen;
  emulator_name: string;
  installed: boolean;
  executable_path: string | null;
  version_hint: string;
}

export interface SecurityLayerCheck {
  layer_number: number;
  layer_name_ar: string;
  passed: boolean;
  details_ar: string;
}

export interface SecurityAuditReport {
  file_name: string;
  safe_to_install: boolean;
  quarantined_deleted: boolean;
  computed_sha256: string | null;
  computed_sha1?: string | null;
  extracted_serial?: string | null;
  matched_official_title?: string | null;
  redump_verified?: boolean;
  detected_format: string | null;
  layers: SecurityLayerCheck[];
  summary_ar: string;
}

export interface CatalogGameEntry {
  id: string;
  serial_id: string;
  title_ar: string;
  title_en: string;
  description_ar: string;
  console: ConsoleGen;
  size_bytes: number;
  size_label: string;
  container_ext: string;
  sha256: string;
  redump_sha1?: string;
  download_url: string;
  source_kind: 'homebrew_direct' | 'verified_disc_profile' | 'user_imported';
  cover_image: string;
  release_year: number;
  genre_ar: string;
  installed: boolean;
  real_file_path?: string;
  playtime_hours: number;
  target_fps: string;
}

export interface LaunchCommandSpec {
  executable: string;
  args: string[];
  config_file_path: string;
  generated_config_content: string;
  launched_process_pid?: number | null;
}

export interface VerifiedDownloadOutcome {
  audit_report: SecurityAuditReport;
  promoted_game_path: string | null;
}

export interface LocalGameImportOutcome {
  chosen_path: string;
  audit_report: SecurityAuditReport;
}

export interface UpdateCheckInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_title: string;
  release_notes: string;
  release_page_url: string;
  installer_download_url: string | null;
  published_at?: string | null;
}
