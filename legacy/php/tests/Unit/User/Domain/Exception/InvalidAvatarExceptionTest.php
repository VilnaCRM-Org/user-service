<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Exception;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\InvalidAvatarException;

final class InvalidAvatarExceptionTest extends UnitTestCase
{
    public function testExposesReasonAndTranslation(): void
    {
        $exception = new InvalidAvatarException('too big');

        $this->assertSame('too big', $exception->getMessage());
        $this->assertSame('error.invalid-avatar', $exception->getTranslationTemplate());
        $this->assertSame(['reason' => 'too big'], $exception->getTranslationArgs());
        $this->assertSame('INVALID_AVATAR', $exception->getErrorCode());
    }
}
