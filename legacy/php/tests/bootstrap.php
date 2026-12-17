<?php

declare(strict_types=1);

use DG\BypassFinals;
use Symfony\Component\Dotenv\Dotenv;

BypassFinals::enable();
require dirname(__DIR__).'/vendor/autoload.php';
// Namespaced function overrides bind at the first call to the function, so they must be
// defined before any test runs, whatever the test order.
require_once __DIR__.'/Unit/User/Infrastructure/Adapter/OpenSslEncryptOverride.inc';

if (file_exists(dirname(__DIR__).'/config/bootstrap.php')) {
    require dirname(__DIR__).'/config/bootstrap.php';
} elseif (method_exists(Dotenv::class, 'bootEnv')) {
    (new Dotenv())->usePutenv()->bootEnv(dirname(__DIR__).'/.env');
}
