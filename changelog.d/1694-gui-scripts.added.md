- **GUI: スクリプトのパネル**: PC に入っている Python で、選んだフォルダのスクリプトを窓から流し、止め、標準出力・標準エラーを
  ログで見る（アプリ版だけ）。流している間は窓がパイプの serve を待ち受け、スクリプトは `lensbench_client.Client.from_env()` で
  窓の系につなぐ（`set`・`edit`・`analyze` は窓に出て、`doc_open` の文書はタブに出る）。`Client.connect(file, ...)` は窓から流せば
  窓に、窓の外なら serve を起こすので、同じスクリプトがどちらでも動く。Python が無ければパネルにそう出すだけで、ほかは今までどおり
