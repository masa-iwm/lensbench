- **近軸像高の視野の射影方式を選べる**: システムの設定 `projection` に、画角 θ と像高の関係を `tan`（f tan θ、デフォルト）・`theta`（f θ）・`equisolid`
  （2f sin(θ/2)）・`stereographic`（2f tan(θ/2)）・`sin`（f sin θ）・`poly`・`table` から選んで書ける。魚眼レンズの視野をセンサ上の高さに近い値で書け、`theta` などでは
  画角が 90° を超えてもよい。`info`・`prescription` などの近軸像高も同じ方式の値になる。プロジェクトファイル・システムファイル・serve の `set_system_data`・
  Python の `System.projection` で使える。.zmx には同じ主光線の角度の視野に直して書く
