import { mount } from '../mount';
import { Layout } from '../components/Layout';
import { Hero } from '../components/Hero';

mount(
  <Layout current="/" next={{ href: '/como-funciona.html', label: 'Cómo funciona' }}>
    {({ openDownload }) => <Hero onOpenDownload={openDownload} />}
  </Layout>,
);
