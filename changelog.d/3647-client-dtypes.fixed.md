- **`lensbench_client` の配列**: 32 bit に入らない整数が黙って別の値になっていた。`ValueError` にし、数でない型は `TypeError` にする。
  光線の番号などは 32 bit の整数のままでも送れる
