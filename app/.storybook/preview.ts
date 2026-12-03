import type { Preview } from '@storybook/sveltekit'
import '../src/routes/layout.css'
import '../src/lib/styles/csfx-design-system.css'
import '../src/lib/styles/csfx-app.css'
import '../src/lib/styles/csfx-components.css'
import '../src/lib/styles/csfx-resource-group.css'
import '../src/lib/styles/csfx-nav.css'
import '../src/lib/styles/csfx-topbar.css'
import { enableStoryNavigation } from './story-navigation'

enableStoryNavigation()

const preview: Preview = {
  parameters: {
    options: {
      storySort: {
        order: ['Design System', ['Foundations', '*'], 'Pages', ['Auth', ['Login', 'Setup', 'Two-factor code', 'Password change'], 'Home', 'Resources', ['All resources', 'Resource groups', 'Resource group', 'Container', 'Add resource', 'Add container', 'Containers', 'Virtual machines', 'Web apps', 'Buckets', 'Volumes', 'DNS', 'API gateways'], 'Monitoring', 'Hardware', 'Ops', 'Settings', ['General', 'Account', 'Users', 'Roles']], '*'],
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