import type { Preview } from '@storybook/sveltekit'
import { themes } from 'storybook/theming'
import '../src/routes/layout.css'
import '../src/lib/styles/csfx-design-system.css'
import '../src/lib/styles/csfx-app.css'
import '../src/lib/styles/csfx-components.css'
import '../src/lib/styles/csfx-resource-group.css'
import '../src/lib/styles/csfx-database.css'
import '../src/lib/styles/csfx-telemetry.css'
import '../src/lib/styles/csfx-nav.css'
import '../src/lib/styles/csfx-topbar.css'
import { enableStoryNavigation } from './story-navigation'
import { enableThemeSync } from './theme-sync'

enableStoryNavigation()
enableThemeSync()

const preview: Preview = {
  parameters: {
    darkMode: {
      current: 'dark',
      dark: { ...themes.dark, appBg: '#0a0a0a', appContentBg: '#0a0a0a', barBg: '#111111' },
      light: { ...themes.light, appBg: '#f4f4f3', appContentBg: '#ffffff', barBg: '#ffffff' },
    },
    options: {
      storySort: {
        order: ['Design System', ['Foundations', '*'], 'Pages', ['Auth', ['Login', 'Setup', 'Two-factor code', 'Password change'], 'Home', 'Resources', ['All resources', 'Resource groups', 'Resource group', 'Container', 'Virtual machine', 'PostgreSQL database', 'Add PostgreSQL database', 'Add resource', 'Add container', 'Containers', 'Virtual machines', 'Web apps', 'Buckets', 'Volumes', 'DNS', 'API gateways'], 'Monitoring', 'Hardware', 'Ops', 'Settings', ['Account', 'General', 'Cluster', 'Patch notes', 'Logs', 'Notifications', 'Backups', 'Users', 'Identity providers', 'Roles']], '*'],
      },
    },
    controls: {
      matchers: {
       color: /(background|color)$/i,
       date: /Date$/i,
      },
    },
    a11y: {
      test: 'todo'
    }
  },
};

export default preview;