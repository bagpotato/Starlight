import { useState } from 'react';
import { Check, Copy, HardDriveDownload, Package } from 'lucide-react';
import { detectPlatform } from '../utils/platform';
import './DownloadPicker.css';

const RELEASE_BASE = 'https://github.com/bagpotato/Starlight/releases/download/v2.0.0';

const WINDOWS_FILES = [
  {
    file: 'Starlight-2.0.0-setup.exe',
    title: 'Installer',
    detail: '10.6 MB. Installs for your user, no administrator needed.',
    icon: HardDriveDownload,
  },
  {
    file: 'starlight-2.0.0.zip',
    title: 'Portable package',
    detail: '5.3 MB. The app and its 8 built-in widgets.',
    icon: Package,
  },
];

// Linux is built from source until a release ships Linux packages.
const CLONE = `git clone -b linux-port https://github.com/bagpotato/Starlight.git
cd Starlight`;

const DISTROS = [
  {
    id: 'nixos',
    name: 'NixOS',
    needs: 'Needs the nix-command and flakes features. Installs into your Nix profile.',
    commands: `${CLONE}
packaging/linux/install-nixos.sh`,
  },
  {
    id: 'debian',
    name: 'Ubuntu and Debian',
    needs: 'Ubuntu 24.04 or Debian 13 and newer, with Rust 1.85+ and Node 20+. Installs into ~/.local.',
    commands: `sudo apt install git build-essential pkg-config libgtk-4-dev libwebkitgtk-6.0-dev libssl-dev
${CLONE}
packaging/linux/install.sh`,
  },
  {
    id: 'fedora',
    name: 'Fedora',
    needs: 'Needs Rust 1.85+ and Node 20+. Installs into ~/.local.',
    commands: `sudo dnf install git gcc pkgconf-pkg-config gtk4-devel webkitgtk6.0-devel openssl-devel
${CLONE}
packaging/linux/install.sh`,
  },
  {
    id: 'arch',
    name: 'Arch',
    needs: 'Needs Rust 1.85+ and Node 20+. Installs into ~/.local.',
    commands: `sudo pacman -S --needed git base-devel gtk4 webkitgtk-6.0 openssl
${CLONE}
packaging/linux/install.sh`,
  },
];

function Choices({ label, options, value, onChange }) {
  return (
    <div className="pick-choices" role="group" aria-label={label}>
      {options.map((o) => (
        <button key={o.id} type="button" aria-pressed={value === o.id} onClick={() => onChange(o.id)}>
          {o.name}
        </button>
      ))}
    </div>
  );
}

function CommandCard({ title, commands }) {
  const [status, setStatus] = useState(null); // { text: commands, ok }
  const shown = status?.text === commands ? status : null;

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(commands);
      setStatus({ text: commands, ok: true });
    } catch {
      setStatus({ text: commands, ok: false });
    }
  };

  return (
    <figure className="pick-card">
      <figcaption>
        <span className="pick-handle" aria-hidden="true">⠿</span>
        <span>{title}</span>
        <button type="button" onClick={copy}>
          {shown?.ok ? <Check size={15} aria-hidden="true" /> : <Copy size={15} aria-hidden="true" />}
          {shown?.ok ? 'Copied' : 'Copy'}
        </button>
      </figcaption>
      <pre tabIndex={0}>
        <code>{commands}</code>
      </pre>
      <p className="pick-status" role="status">
        {shown && !shown.ok ? 'Copying failed. Select the text and copy it by hand.' : ''}
      </p>
    </figure>
  );
}

export function DownloadPicker() {
  const [platform, setPlatform] = useState(detectPlatform);
  const [distroId, setDistroId] = useState(DISTROS[0].id);
  const distro = DISTROS.find((d) => d.id === distroId);

  return (
    <div className="pick">
      <Choices
        label="Operating system"
        options={[{ id: 'windows', name: 'Windows' }, { id: 'linux', name: 'Linux' }]}
        value={platform}
        onChange={setPlatform}
      />

      {platform === 'windows' ? (
        <>
          {WINDOWS_FILES.map(({ file, title, detail, icon: Icon }) => (
            <a key={file} className="pick-file" href={`${RELEASE_BASE}/${file}`} download={file}>
              <Icon size={22} aria-hidden="true" />
              <span>
                <strong>{title}</strong>
                <span>{detail}</span>
                <code>{file}</code>
              </span>
            </a>
          ))}
          <p className="pick-note">
            Windows 10 22H2 or Windows 11, 64-bit. The release is not code-signed yet, so SmartScreen
            may ask you to confirm the first launch.
          </p>
        </>
      ) : (
        <>
          <Choices label="Distribution" options={DISTROS} value={distroId} onChange={setDistroId} />
          <CommandCard title={`Install on ${distro.name}`} commands={distro.commands} />
          <p className="pick-note">{distro.needs}</p>
          <p className="pick-note">
            Linux is new. Browser extensions, widget location and network-level ad blocking are not
            available yet; cosmetic ad filtering works.
          </p>
        </>
      )}
    </div>
  );
}
