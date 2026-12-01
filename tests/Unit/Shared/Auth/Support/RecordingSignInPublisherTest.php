<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Auth\Support;

use App\Tests\Shared\Auth\Support\RecordingSignInPublisher;
use App\Tests\Unit\UnitTestCase;
use App\User\Infrastructure\Publisher\SignInPublisherInterface;

final class RecordingSignInPublisherTest extends UnitTestCase
{
    public function testStartsWithoutRecordedEvents(): void
    {
        $publisher = new RecordingSignInPublisher(
            $this->createMock(SignInPublisherInterface::class)
        );

        $this->assertSame([], $publisher->signedInEvents());
        $this->assertSame([], $publisher->failedEvents());
    }

    public function testPublishSignedInRecordsAndDelegates(): void
    {
        $inner = $this->createMock(SignInPublisherInterface::class);
        $inner->expects($this->once())
            ->method('publishSignedIn')
            ->with('user-id', 'user@example.com', 'session-id', '127.0.0.1', 'agent', true);

        $publisher = new RecordingSignInPublisher($inner);
        $publisher->publishSignedIn(
            'user-id',
            'user@example.com',
            'session-id',
            '127.0.0.1',
            'agent',
            true
        );

        $this->assertSame(
            [['userId' => 'user-id', 'email' => 'user@example.com', 'sessionId' => 'session-id']],
            $publisher->signedInEvents()
        );
        $this->assertSame([], $publisher->failedEvents());
    }

    public function testPublishFailedRecordsAndDelegates(): void
    {
        $inner = $this->createMock(SignInPublisherInterface::class);
        $inner->expects($this->once())
            ->method('publishFailed')
            ->with('user@example.com', '127.0.0.1', 'agent', 'invalid_credentials');

        $publisher = new RecordingSignInPublisher($inner);
        $publisher->publishFailed(
            'user@example.com',
            '127.0.0.1',
            'agent',
            'invalid_credentials'
        );

        $this->assertSame(
            [['email' => 'user@example.com', 'reason' => 'invalid_credentials']],
            $publisher->failedEvents()
        );
        $this->assertSame([], $publisher->signedInEvents());
    }

    public function testPublishLockedOutDelegatesWithoutRecording(): void
    {
        $inner = $this->createMock(SignInPublisherInterface::class);
        $inner->expects($this->once())
            ->method('publishLockedOut')
            ->with('user@example.com', 5, 900);

        $publisher = new RecordingSignInPublisher($inner);
        $publisher->publishLockedOut('user@example.com', 5, 900);

        $this->assertSame([], $publisher->signedInEvents());
        $this->assertSame([], $publisher->failedEvents());
    }
}
