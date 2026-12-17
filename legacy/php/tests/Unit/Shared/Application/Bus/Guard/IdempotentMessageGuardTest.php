<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Bus\Guard;

use App\Shared\Application\Bus\Guard\IdempotentMessageGuard;
use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Domain\ValueObject\Claim;
use App\Shared\Domain\ValueObject\ClaimResult;
use App\Shared\Domain\ValueObject\GuardOutcome;
use App\Tests\Unit\UnitTestCase;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\LoggerInterface;
use RuntimeException;

final class IdempotentMessageGuardTest extends UnitTestCase
{
    private const TOKEN = 'claim-token';

    private ProcessedMessageRepositoryInterface&MockObject $repository;
    private LoggerInterface&MockObject $logger;
    private IdempotentMessageGuard $guard;
    private string $messageId;
    private int $runs = 0;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->repository = $this->createMock(ProcessedMessageRepositoryInterface::class);
        $this->logger = $this->createMock(LoggerInterface::class);
        $this->guard = new IdempotentMessageGuard($this->repository, $this->logger);
        $this->messageId = $this->faker->uuid();
    }

    public function testRunsTheWorkAndCompletesTheClaim(): void
    {
        $this->claimReturns(new Claim(ClaimResult::Claimed, self::TOKEN));
        $this->repository->expects($this->once())
            ->method('complete')
            ->with('Type', $this->messageId, self::TOKEN);
        $this->repository->expects($this->never())->method('release');

        self::assertSame(
            GuardOutcome::Processed,
            $this->guard->run('Type', $this->messageId, $this->work())
        );
        self::assertSame(1, $this->runs);
    }

    public function testSkipsAMessageThatWasAlreadyProcessed(): void
    {
        $this->claimReturns(new Claim(ClaimResult::AlreadyProcessed));
        $this->repository->expects($this->never())->method('complete');
        $this->logger->expects($this->once())->method('info')->with(
            'Skipped a redelivered message that was already processed',
            ['message_type' => 'Type', 'message_id' => $this->messageId]
        );

        self::assertSame(
            GuardOutcome::Skipped,
            $this->guard->run('Type', $this->messageId, $this->work())
        );
        self::assertSame(0, $this->runs);
    }

    public function testReportsAMessageThatAnotherWorkerHoldsAsBusy(): void
    {
        $this->claimReturns(new Claim(ClaimResult::Busy));
        $this->repository->expects($this->never())->method('release');
        $this->repository->expects($this->never())->method('complete');
        $this->logger->expects($this->once())->method('info')->with(
            'Deferred a message that another worker is processing',
            ['message_type' => 'Type', 'message_id' => $this->messageId]
        );

        self::assertSame(
            GuardOutcome::Busy,
            $this->guard->run('Type', $this->messageId, $this->work())
        );
        self::assertSame(0, $this->runs);
    }

    public function testReleasesTheClaimAndRethrowsTheOriginalFailure(): void
    {
        $this->claimReturns(new Claim(ClaimResult::Claimed, self::TOKEN));
        $error = new RuntimeException('handler failed');
        $this->repository->expects($this->once())
            ->method('release')
            ->with('Type', $this->messageId, self::TOKEN);
        $this->repository->expects($this->never())->method('complete');

        $this->expectExceptionObject($error);

        $this->guard->run('Type', $this->messageId, static function () use ($error): void {
            throw $error;
        });
    }

    public function testAFailedReleaseIsLoggedAndTheOriginalFailureIsRethrown(): void
    {
        $this->claimReturns(new Claim(ClaimResult::Claimed, self::TOKEN));
        $error = new RuntimeException('handler failed');
        $this->repository->method('release')
            ->willThrowException(new RuntimeException('mongo down'));
        $this->expectWarning('release');

        try {
            $this->guard->run('Type', $this->messageId, static function () use ($error): void {
                throw $error;
            });
            self::fail('The original failure must be rethrown.');
        } catch (RuntimeException $caught) {
            self::assertSame($error, $caught);
        }
    }

    public function testAFailedCompletionIsLoggedAndDoesNotFailTheMessage(): void
    {
        $this->claimReturns(new Claim(ClaimResult::Claimed, self::TOKEN));
        $this->repository->method('complete')
            ->willThrowException(new RuntimeException('mongo down'));
        $this->expectWarning('complete');

        self::assertSame(
            GuardOutcome::Processed,
            $this->guard->run('Type', $this->messageId, $this->work())
        );
    }

    private function expectWarning(string $operation): void
    {
        $this->logger->expects($this->once())->method('warning')->with(
            'Failed to ' . $operation . ' a processed message',
            [
                'message_type' => 'Type',
                'message_id' => $this->messageId,
                'error' => 'mongo down',
                'exception_class' => RuntimeException::class,
            ]
        );
    }

    private function claimReturns(Claim $result): void
    {
        $this->repository->expects($this->once())
            ->method('claim')
            ->with('Type', $this->messageId)
            ->willReturn($result);
    }

    private function work(): callable
    {
        return function (): void {
            ++$this->runs;
        };
    }
}
