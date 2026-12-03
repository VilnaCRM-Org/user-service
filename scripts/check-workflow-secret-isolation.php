<?php

declare(strict_types=1);

/*
 * Usage: php scripts/check-workflow-secret-isolation.php [workflows-directory]
 */

use App\Tools\WorkflowJobInspector;
use App\Tools\WorkflowSecretIsolationChecker;

require __DIR__ . '/../vendor/autoload.php';
require_once __DIR__ . '/WorkflowJobInspector.php';
require_once __DIR__ . '/WorkflowSecretIsolationChecker.php';

$checker = new WorkflowSecretIsolationChecker(new WorkflowJobInspector());

exit($checker->run($argv[1] ?? __DIR__ . '/../.github/workflows'));
