import { mount } from 'svelte'
import './app.css'
import App from './App.svelte'
import Panel from './Panel.svelte'

// Fora do Tauri (navegador, em desenvolvimento) a UI roda contra dados de exemplo.
if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) await import('./mock')

// A mesma página serve as duas janelas; o painel flutuante abre em `#panel`.
const app = mount(location.hash === '#panel' ? Panel : App, {
  target: document.getElementById('app')!,
})

export default app
