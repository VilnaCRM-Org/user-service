<?php

declare(strict_types=1);

/*
 * Usage: php scripts/check-workflow-secret-isolation.php [workflows-directory]
 */

use App\Tools\WorkflowEnvLeakInspector;
use App\Tools\WorkflowExpressionExtractor;
use App\Tools\WorkflowJobInspector;
use App\Tools\WorkflowPermissionInspector;
use App\Tools\WorkflowSecretIsolationChecker;
use App\Tools\WorkflowTrustedPathInspector;

require __DIR__ . '/../vendor/autoload.php';
require_once __DIR__ . '/WorkflowExpressionExtractor.php';
require_once __DIR__ . '/WorkflowEnvLeakInspector.php';
require_once __DIR__ . '/WorkflowJobInspector.php';
require_once __DIR__ . '/WorkflowPermissionInspector.php';
require_once __DIR__ . '/WorkflowTrustedPathInspector.php';
require_once __DIR__ . '/WorkflowSecretIsolationChecker.php';

$expressions = new WorkflowExpressionExtractor();
$checker = new WorkflowSecretIsolationChecker(
    new WorkflowJobInspector(new WorkflowTrustedPathInspector(), $expressions),
    new WorkflowPermissionInspector(),
    new WorkflowEnvLeakInspector($expressions),
);

exit($checker->run($argv[1] ?? __DIR__ . '/../.github/workflows'));
