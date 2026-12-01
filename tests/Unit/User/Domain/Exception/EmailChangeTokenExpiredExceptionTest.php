<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Exception;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\EmailChangeTokenExpiredException;

final class EmailChangeTokenExpiredExceptionTest extends UnitTestCase
{
    public function testExceptionMessage(): void
    {
        $exception = new EmailChangeTokenExpiredException();

        $this->assertSame('Email change token has expired', $exception->getMessage());
    }

    public function testExceptionCode(): void
    {
        $exception = new EmailChangeTokenExpiredException();

        $this->assertSame(0, $exception->getCode());
    }

    public function testGetErrorCode(): void
    {
        $exception = new EmailChangeTokenExpiredException();

        $this->assertSame('EMAIL_CHANGE_TOKEN_EXPIRED', $exception->getErrorCode());
    }

    public function testGetTranslationTemplate(): void
    {
        $exception = new EmailChangeTokenExpiredException();

        $this->assertSame(
            'error.email-change-token-expired',
            $exception->getTranslationTemplate()
        );
    }
}
