import { mount } from '../mount';
import { Layout } from '../components/Layout';
import { Steps } from '../components/Sections';

mount(
  <Layout current="/como-funciona.html" next={{ href: '/demo.html', label: 'Try the interactive demo' }}>
    <Steps />
  </Layout>,
);
