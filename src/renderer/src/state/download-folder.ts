import { invoke } from '@tauri-apps/api/core'
import { create } from 'zustand'

/** Where downloaded tracks are saved, as the desktop shell reports it. */
export interface DownloadFolder {
  path: string
  isDefault: boolean
}

interface DownloadFolderStore {
  /** `null` until the shell has answered. */
  folder: DownloadFolder | null
  error: string | null
  load: () => Promise<void>
  /** Opens the system's folder dialog; cancelling it changes nothing. */
  choose: () => Promise<void>
  /** Goes back to Downloads/Decktector. */
  reset: () => Promise<void>
}

/**
 * Mirrors the folder kept by the shell. It is not a renderer setting: the
 * path only ever comes from the native dialog.
 */
export const useDownloadFolder = create<DownloadFolderStore>((set) => {
  const ask = async (command: string): Promise<void> => {
    try {
      set({ folder: await invoke<DownloadFolder>(command), error: null })
    } catch (error) {
      console.error(`${command} failed:`, error)
      set({ error: error instanceof Error ? error.message : String(error) })
    }
  }

  return {
    folder: null,
    error: null,
    load: () => ask('download_folder'),
    choose: () => ask('choose_download_folder'),
    reset: () => ask('reset_download_folder')
  }
})
