<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Application\Factory\PasskeyConfigurationFactory;
use App\User\Application\Transformer\PasskeyAllowedOriginTransformer;
use App\User\Application\Validator\PasskeyRpIdValidator;
use InvalidArgumentException;

final class PasskeyConfigurationFactoryBoundaryTest extends UnitTestCase
{
    private const MAXIMUM_SECONDS = 600;

    public function testTimeoutAndChallengeTtlAtTheMaximumAreAccepted(): void
    {
        $configuration = $this->createConfiguration(
            self::MAXIMUM_SECONDS,
            self::MAXIMUM_SECONDS
        );

        self::assertSame(self::MAXIMUM_SECONDS * 1000, $configuration->getTimeoutMilliseconds());
    }

    public function testTimeoutOneAboveTheMaximumIsRejected(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Passkey timeout must not exceed 600 seconds.');

        $this->createConfiguration(self::MAXIMUM_SECONDS + 1, 60);
    }

    public function testChallengeTtlOneAboveTheMaximumIsRejected(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Passkey challenge TTL must not exceed 600 seconds.');

        $this->createConfiguration(60, self::MAXIMUM_SECONDS + 1);
    }

    public function testUppercaseRpIdIsAcceptedAndNormalizedToLowercase(): void
    {
        $configuration = $this->factory()->create(
            'EXAMPLE.COM',
            'Example',
            'https://example.com',
            60,
            60
        );

        self::assertSame('example.com', $configuration->getRpId());
    }

    public function testUppercaseRpIdWithTrailingDotIsRejected(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Passkey relying party ID must be a host name.');

        $this->factory()->create('EXAMPLE.COM.', 'Example', 'https://example.com', 60, 60);
    }

    private function createConfiguration(int $timeout, int $ttl): PasskeyConfiguration
    {
        return $this->factory()->create(
            'example.com',
            'Example',
            'https://example.com',
            $timeout,
            $ttl
        );
    }

    private function factory(): PasskeyConfigurationFactory
    {
        return new PasskeyConfigurationFactory(
            new PasskeyAllowedOriginTransformer(),
            new PasskeyRpIdValidator()
        );
    }
}
