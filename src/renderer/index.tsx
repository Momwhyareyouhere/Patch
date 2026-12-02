import './api';
import './monacoSetup';
import { createRoot } from 'react-dom/client';
import App from './App';

const root = createRoot(document.getElementById('root')!);
root.render(<App />);
(window as any).__patchLog?.('info', 'UI started');
