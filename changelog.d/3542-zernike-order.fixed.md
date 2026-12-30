- **Zernike の Standard と Fringe の切り替え**: 面の種類を SZERNSAG と FZERNSAG の間で替えると（serve・Python の `set_surface_type`）、係数が
  前の順のまま残り、.zmx に書くと別の形になっていた。新しい順と規格化に書き直し、.zmx でも同じ形を保つ（Fringe に無い高次の項があれば、替えずに理由を出す）
