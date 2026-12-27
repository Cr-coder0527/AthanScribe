import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type AppInfo = {
  name: string;
  version: string;
};

function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    invoke<AppInfo>("app_info")
      .then(setInfo)
      .catch((e) => setError(String(e)));
  }, []);

  return (
    <main className="app">
      {info && <p className="version">{`${info.name} v${info.version}`}</p>}
      {error && <p className="error">Backend unavailable: {error}</p>}
      <p className="burmese">မင်္ဂလာပါ — AthanScribe</p>
    </main>
  );
}

export default App;
