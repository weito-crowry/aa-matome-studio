import "./App.css";

function App() {
  return (
    <main className="container">
      <p className="eyebrow">AA MATOME STUDIO</p>
      <h1>開発環境が起動しました</h1>
      <p className="lead">
        Tauri 2、React、TypeScript、Vite、Rust を使うデスクトップアプリの基盤です。
      </p>
      <section className="status-card" aria-label="開発基盤の状態">
        <span className="status-dot" aria-hidden="true" />
        <div>
          <strong>スケルトン準備完了</strong>
          <p>アプリケーション機能は次の Wave で実装します。</p>
        </div>
      </section>
    </main>
  );
}

export default App;
