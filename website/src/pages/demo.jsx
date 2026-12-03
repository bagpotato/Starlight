import { mount } from '../mount';
import { Layout } from '../components/Layout';
import { InteractiveDemo } from '../components/InteractiveDemo';

mount(
  <Layout current="/demo.html" next={{ href: '/widgets.html', label: 'Widgets' }}>
    {({ renderedScheme }) => <InteractiveDemo renderedScheme={renderedScheme} />}
  </Layout>,
);
