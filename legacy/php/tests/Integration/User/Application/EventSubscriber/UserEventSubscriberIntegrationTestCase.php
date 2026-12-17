<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Application\EventSubscriber;

use App\Tests\Integration\User\UserIntegrationTestCase;

/**
 * Groups the event-subscriber integration tests under one parent, so that the
 * user integration test case keeps a balanced class hierarchy.
 */
abstract class UserEventSubscriberIntegrationTestCase extends UserIntegrationTestCase
{
}
