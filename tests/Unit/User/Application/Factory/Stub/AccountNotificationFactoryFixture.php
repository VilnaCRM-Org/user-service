<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory\Stub;

use App\User\Application\Factory\AccountNotificationFactory;
use Symfony\Component\Uid\Factory\NameBasedUuidFactory;
use Symfony\Component\Uid\Uuid;
use Symfony\Component\Uid\UuidV5;

/**
 * Builds the factory with the namespace that services.yaml configures.
 */
final class AccountNotificationFactoryFixture
{
    public const ENVELOPE_ID_NAMESPACE = 'b73ffec5-4b35-42d6-af14-8d81d3085689';

    public static function create(): AccountNotificationFactory
    {
        return new AccountNotificationFactory(new NameBasedUuidFactory(
            UuidV5::class,
            Uuid::fromString(self::ENVELOPE_ID_NAMESPACE)
        ));
    }
}
