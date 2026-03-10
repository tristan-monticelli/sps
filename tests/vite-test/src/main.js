import heroUrl from './test.png?sps';

document.getElementById('app').innerHTML = `
  <p>SPS asset URL: <code>${heroUrl}</code></p>
  <p>Image converted to .sps at build time via vite-plugin-sps.</p>
`;
