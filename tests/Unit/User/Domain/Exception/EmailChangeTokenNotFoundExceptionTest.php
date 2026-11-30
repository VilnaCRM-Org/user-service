<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Exception;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\EmailChangeTokenNotFoundException;

final class EmailChangeTokenNotFoundExceptionTest extends UnitTestCase
{
    public function testExceptionMessage(): void
    {
        $exception = new EmailChangeTokenNotFoundException();

        $this->assertSame('Email change token not found', $exception->getMessage());
    }

    public function testExceptionCode(): void
    {
        $exception = new EmailChangeTokenNotFoundException();

        $this->assertSame(0, $exception->getCode());
    }

    public function testGetErrorCode(): void
    {
        $exception = new EmailChangeTokenNotFoundException();

        $this->assertSame('EMAIL_CHANGE_TOKEN_NOT_FOUND', $exception->getErrorCode());
    }

    public function testGetTranslationTemplate(): void
    {
        $exception = new EmailChangeTokenNotFoundException();

        $this->assertSame(
            'error.email-change-token-not-found',
            $exception->getTranslationTemplate()
        );
    }
}
