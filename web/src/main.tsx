import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
import { reloadOnStaleBuild } from './community/reload'
import { sendOwnerToken } from './community/site'

reloadOnStaleBuild()
sendOwnerToken(window)

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
)
