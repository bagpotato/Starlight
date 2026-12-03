import { IpcClient, isWebView2 } from './client';
import { MockBackend } from './mockBackend';

let mockBackendInstance: MockBackend | null = null;

function createDefaultClient(): IpcClient {
  if (isWebView2()) {
    return new IpcClient();
  }
  mockBackendInstance = new MockBackend();
  return new IpcClient(mockBackendInstance);
}

export const ipc = createDefaultClient();

export function getMockBackend(): MockBackend | null {
  return mockBackendInstance;
}

export { IpcClient, isWebView2, MockBackend };
export type { IpcTransport } from './mockBackend';
