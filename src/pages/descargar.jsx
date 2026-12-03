import { mount } from '../mount';
import { Layout } from '../components/Layout';
import { DownloadBand } from '../components/Sections';

mount(
  <Layout current="/descargar.html">
    {({ openDownload }) => <DownloadBand onOpenDownload={openDownload} />}
  </Layout>,
);
