import { mount } from 'svelte'
import '@fontsource/barlow/latin-400.css'
import '@fontsource/barlow/latin-600.css'
import '@fontsource/barlow-semi-condensed/latin-600.css'
import '@fontsource/barlow-semi-condensed/latin-700.css'
import './app.css'
import { restoreChoices } from './lib/choices'

// The app reads its settings as it loads, so they come first.
await restoreChoices()
const { default: App } = await import('./App.svelte')
mount(App, { target: document.getElementById('app')! })
