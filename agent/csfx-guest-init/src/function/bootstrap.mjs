import { existsSync } from 'node:fs';
import { createServer } from 'node:http';
import { pathToFileURL } from 'node:url';

const TASK_ROOT = '/var/task';
const EXTENSIONS = ['mjs', 'js', 'cjs'];
const REQUEST_ID_HEADER = 'x-csfx-request-id';

function handlerTarget(value) {
  const split = value.lastIndexOf('.');
  const base = `${TASK_ROOT}/${value.slice(0, split)}`;
  const file = EXTENSIONS.map((extension) => `${base}.${extension}`).find(existsSync);
  if (!file) {
    throw new Error(`handler module ${value.slice(0, split)} was not found in the function code`);
  }
  return { file, name: value.slice(split + 1) };
}

async function loadHandler(value) {
  const { file, name } = handlerTarget(value);
  const loaded = await import(pathToFileURL(file).href);
  const handler = loaded[name] ?? loaded.default?.[name];
  if (typeof handler !== 'function') {
    throw new Error(`handler ${value} is not an exported function`);
  }
  return handler;
}

async function readBody(request) {
  const chunks = [];
  for await (const chunk of request) {
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

function toEvent(request, body) {
  const url = new URL(request.url, 'http://function');
  const text = body.toString('utf8');
  const binary = !Buffer.from(text, 'utf8').equals(body);
  return {
    method: request.method,
    path: url.pathname,
    query: Object.fromEntries(url.searchParams),
    headers: request.headers,
    body: binary ? body.toString('base64') : text,
    isBase64Encoded: binary,
  };
}

function toResponse(result) {
  if (result === undefined || result === null) {
    return { status: 204, headers: {}, body: '' };
  }
  if (typeof result === 'object' && Number.isInteger(result.statusCode)) {
    const { statusCode, headers = {}, body = '', isBase64Encoded = false } = result;
    const text = typeof body === 'string' ? body : JSON.stringify(body);
    return { status: statusCode, headers, body: Buffer.from(text, isBase64Encoded ? 'base64' : 'utf8') };
  }
  return {
    status: 200,
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(result),
  };
}

async function respond(handler, request, response) {
  try {
    const event = toEvent(request, await readBody(request));
    const context = { requestId: request.headers[REQUEST_ID_HEADER] };
    const { status, headers, body } = toResponse(await handler(event, context));
    response.writeHead(status, headers);
    response.end(body);
  } catch (error) {
    process.stderr.write(`${error?.stack ?? error}\n`);
    response.writeHead(502, { 'content-type': 'application/json' });
    response.end(JSON.stringify({ error: 'the function raised an error' }));
  }
}

process.on('SIGTERM', () => process.exit(0));
const handler = await loadHandler(process.env.CSFX_FUNCTION_HANDLER);
createServer((request, response) => respond(handler, request, response)).listen(
  Number(process.env.PORT),
  '127.0.0.1',
);
