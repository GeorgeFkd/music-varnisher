import { invoke } from "@tauri-apps/api/core";
import type {
  AppConfig,
  CalculatePlanRequest,
  ExecutePlanRequest,
  FolderOverride,
  FolderScan,
  GlobalSettings,
  LoadedConfig,
  Plan,
  PlannedTrack,
  PluginConfig,
} from "../types/musicVarnisher.ts";

export type { FolderScan };

export function loadConfig(): Promise<LoadedConfig> {
  return invoke<LoadedConfig>("load_config");
}

export function saveConfig(config: AppConfig): Promise<void> {
  return invoke<void>("save_config", { config });
}

export function scanMusicFolder(folderPath: string): Promise<FolderScan> {
  return invoke<FolderScan>("scan_music_folder", { folderPath });
}

export async function calculatePlan(
  sourceFolder: string,
  global: GlobalSettings,
  overrides: Record<string, FolderOverride>,
  existingPlan: Plan | null
): Promise<Plan> {
  const req: CalculatePlanRequest = {
    sourceFolder,
    global,
    overrides,
    existingPlan,
  };
  return invoke<Plan>("calculate_plan", { req });
}

export function removeArtistFromTracks(
  artist: string,
  tracks: PlannedTrack[],
  plugins: PluginConfig[]
): Promise<PlannedTrack[]> {
  return invoke<PlannedTrack[]>("remove_artist_from_tracks", {
    artist,
    tracks,
    plugins,
  });
}

export async function executePlan(
  sourceFolder: string,
  global: GlobalSettings,
  overrides: Record<string, FolderOverride>,
  plan: Plan
): Promise<string> {
  const req: ExecutePlanRequest = {
    sourceFolder,
    global,
    overrides,
    plan,
  };
  return invoke<string>("execute_plan", { req });
}
