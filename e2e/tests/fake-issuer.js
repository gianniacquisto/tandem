// @ts-check
// A fake OpenID Connect issuer for the single sign-on case, on Node's own
// `http` and `crypto` (no package). It serves discovery, a key set, a sign-in
// page that asks for an email, and a token endpoint that checks the PKCE
// verifier and the client's secret, then signs an ES256 ID token. The key is
// generated for each run; nothing here is a real credential.
const http = require('node:http');
const crypto = require('node:crypto');

const CLIENT_ID = 'tandem-e2e-client';
const CLIENT_SECRET = crypto.randomBytes(24).toString('hex');

const b64 = (value) => Buffer.from(value).toString('base64url');

function escapeHtml(text) {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

/**
 * Starts the issuer on a free loopback port. `issuer` is its address and the
 * value `TANDEM_SSO_OIDC_ISSUER` takes.
 */
async function startIssuer() {
  const { publicKey, privateKey } = crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const jwk = { ...publicKey.export({ format: 'jwk' }), kid: 'e2e-key', alg: 'ES256', use: 'sig' };
  /** @type {Map<string, {email: string, nonce: string, challenge: string, redirect: string}>} */
  const codes = new Map();
  let issuer = '';

  const sign = (claims) => {
    const header = b64(JSON.stringify({ alg: 'ES256', kid: 'e2e-key', typ: 'JWT' }));
    const body = b64(JSON.stringify(claims));
    const signature = crypto.sign('sha256', Buffer.from(`${header}.${body}`), { key: privateKey, dsaEncoding: 'ieee-p1363' });
    return `${header}.${body}.${b64(signature)}`;
  };

  const readBody = (request) => new Promise((resolve) => {
    let data = '';
    request.on('data', (chunk) => { data += chunk; });
    request.on('end', () => resolve(data));
  });

  const server = http.createServer(async (request, response) => {
    const url = new URL(request.url || '/', issuer);
    const json = (status, value) => {
      response.writeHead(status, { 'Content-Type': 'application/json' });
      response.end(JSON.stringify(value));
    };
    if (url.pathname === '/.well-known/openid-configuration') {
      return json(200, {
        issuer,
        authorization_endpoint: `${issuer}/authorize`,
        token_endpoint: `${issuer}/token`,
        jwks_uri: `${issuer}/jwks`,
        token_endpoint_auth_methods_supported: ['client_secret_basic', 'client_secret_post'],
      });
    }
    if (url.pathname === '/jwks') {
      return json(200, { keys: [jwk] });
    }
    if (url.pathname === '/authorize') {
      // The sign-in page: one field, the email the person signs in as.
      const hidden = ['redirect_uri', 'state', 'nonce', 'code_challenge', 'client_id']
        .map((name) => `<input type="hidden" name="${name}" value="${escapeHtml(url.searchParams.get(name) || '')}">`)
        .join('');
      response.writeHead(200, { 'Content-Type': 'text/html' });
      return response.end(`<!doctype html><title>Fake issuer</title><h1>Fake issuer</h1>
        <form method="get" action="/finish">${hidden}
        <label>Email <input name="email" type="email" required></label>
        <button type="submit">Sign in at the fake issuer</button></form>`);
    }
    if (url.pathname === '/finish') {
      const code = crypto.randomBytes(16).toString('hex');
      codes.set(code, {
        email: url.searchParams.get('email') || '',
        nonce: url.searchParams.get('nonce') || '',
        challenge: url.searchParams.get('code_challenge') || '',
        redirect: url.searchParams.get('redirect_uri') || '',
      });
      const back = new URL(url.searchParams.get('redirect_uri') || '/');
      back.searchParams.set('code', code);
      back.searchParams.set('state', url.searchParams.get('state') || '');
      response.writeHead(302, { Location: back.toString() });
      return response.end();
    }
    if (url.pathname === '/token' && request.method === 'POST') {
      const form = new URLSearchParams(await readBody(request));
      const basic = /^Basic (.+)$/.exec(request.headers.authorization || '');
      const [id, secret] = basic
        ? Buffer.from(basic[1], 'base64').toString().split(':').map(decodeURIComponent)
        : [form.get('client_id'), form.get('client_secret')];
      const entry = codes.get(form.get('code') || '');
      codes.delete(form.get('code') || '');
      const verifier = form.get('code_verifier') || '';
      const challenge = crypto.createHash('sha256').update(verifier).digest('base64url');
      if (id !== CLIENT_ID || secret !== CLIENT_SECRET || !entry || entry.challenge !== challenge || entry.redirect !== form.get('redirect_uri')) {
        return json(400, { error: 'invalid_grant' });
      }
      const now = Math.floor(Date.now() / 1000);
      return json(200, {
        access_token: 'not-used',
        token_type: 'Bearer',
        id_token: sign({
          iss: issuer,
          aud: CLIENT_ID,
          sub: `subject-${entry.email}`,
          email: entry.email,
          email_verified: true,
          nonce: entry.nonce,
          iat: now,
          exp: now + 300,
        }),
      });
    }
    response.writeHead(404);
    return response.end();
  });

  await new Promise((resolve) => server.listen(0, '127.0.0.1', () => resolve(undefined)));
  issuer = `http://127.0.0.1:${/** @type {import('node:net').AddressInfo} */ (server.address()).port}`;
  return {
    issuer,
    clientId: CLIENT_ID,
    clientSecret: CLIENT_SECRET,
    stop: () => new Promise((resolve) => { server.close(() => resolve(undefined)); server.closeAllConnections(); }),
  };
}

module.exports = { startIssuer };
