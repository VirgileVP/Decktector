import '@fontsource-variable/geist'
import '@fontsource-variable/geist-mono'
import './assets/main.css'

import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App'
import { preloadCanvasFont } from './lib/canvas-font'
import { panelParams } from './panels/params'
import { PanelWindow } from './panels/PanelWindow'
import { openRemoteScreen } from './state/remote-screen'

preloadCanvasFont()

const params = panelParams(window.location)

const render = (): void =>
  createRoot(document.getElementById('root')!).render(
    <StrictMode>{params ? <PanelWindow params={params} /> : <App />}</StrictMode>
  )

// Settings first, so a named screen never flashes this browser's own.
void openRemoteScreen(params !== null).finally(render)
