- **serve の `doc_edit` の操作を足した**: ブロックを動かす（`move_block`、群への出し入れも）・id を変える（`rename_block`）、
  状態を足す・名前を変える・消す・値を変える（`add_state`・`rename_state`・`remove_state`・`set_state`）。id を変えると、その id を
  指す所（状態の値・状態のピックアップ・光束の折り返し・視野の条件の面・`glrs`・`surface_ops`・合流の入る BS・機構部品）も一緒に変わる
- **ブロックを消すと参照も消える**: `remove_block` は、消えたブロックを指す状態の値・ピックアップ・光束の折り返し・`surface_ops`・
  `glrs`・機構部品の `on`・`holds` も消す。視野の条件の面・合流が指しているときと、操作で無い id を指す所ができたときは誤りにする
