import { beforeEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { useDownloadFolder } from './download-folder'

const DEFAULT_FOLDER = { path: '/Users/dj/Downloads/Decktector', isDefault: true }
const CHOSEN_FOLDER = { path: '/Volumes/USB/Tracks', isDefault: false }

describe('useDownloadFolder', () => {
  beforeEach(() => {
    invoke.mockReset()
    useDownloadFolder.setState({ folder: null, error: null })
  })

  it('shows the folder the shell answers with', async () => {
    invoke.mockResolvedValueOnce(DEFAULT_FOLDER).mockResolvedValueOnce(CHOSEN_FOLDER)

    await useDownloadFolder.getState().load()
    expect(useDownloadFolder.getState().folder).toEqual(DEFAULT_FOLDER)

    await useDownloadFolder.getState().choose()
    expect(useDownloadFolder.getState().folder).toEqual(CHOSEN_FOLDER)
    expect(invoke.mock.calls).toEqual([['download_folder'], ['choose_download_folder']])
  })

  it('keeps the folder on a failure, and clears the error on the next success', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    useDownloadFolder.setState({ folder: CHOSEN_FOLDER })
    invoke.mockRejectedValueOnce('could not save').mockResolvedValueOnce(DEFAULT_FOLDER)

    await useDownloadFolder.getState().reset()
    expect(useDownloadFolder.getState()).toMatchObject({
      folder: CHOSEN_FOLDER,
      error: 'could not save'
    })

    await useDownloadFolder.getState().reset()
    expect(useDownloadFolder.getState()).toMatchObject({ folder: DEFAULT_FOLDER, error: null })
  })
})
